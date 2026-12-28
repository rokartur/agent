//! The doctor in the window, under Settings → Diagnostics. T3 Code's Settings has a Database section that offers to
//! reclaim space, or gives the command to run on that machine (DatabaseStorageNotice). This one shows the whole check of
//! Agent's store: what it holds, what is wrong, the repairs the running store allows, and the command for the ones that
//! need Agent closed. The account check runs the Agent CLI's `agent doctor`, and only when asked: it reaches every
//! provider an account is saved for.

use std::time::Duration;

use ade_host::doctor::model::{AccountState, AccountsReport, Repair, RepairId, RepairOutcome, Report};
use ade_host::doctor::{doctor_accounts, doctor_inspect, doctor_repair};
use ade_host::shell::AppHandle;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Role, SharedString, Subscription, Task, WeakEntity, Window, div, px};

use super::doctor_model::*;
use super::parts::Copied;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::badge::Tone;
use crate::ui::kit::button::Variant;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::selectable::{selectable, words};
use crate::ui::tools::layout::{Confirm, Row, about, code, controls, group, note, section, small, state_badge};

const REPORT: &str = "doctor/report";

/// The three sections: it checks the store when it first shows, and again only when asked.
pub struct Doctor {
    report: Held<Report>,
    outcome: Option<RepairOutcome>,
    repair_error: SharedString,
    accounts: Option<AccountsReport>,
    accounts_error: SharedString,
    accounts_running: bool,
    provider: SharedString,
    copied: Entity<Copied>,
    _changes: [Subscription; 2],
}

impl Doctor {
    pub fn new(cx: &mut Context<Doctor>) -> Doctor {
        let report = query::query(REPORT, |app: AppHandle| async move { doctor_inspect(app.state()).await }, cx).fresh_for(query::ALWAYS, cx);
        let copied = cx.new(|_| Copied::default());
        let _changes = [query::watch(&report, cx), cx.observe(&copied, |_, _, cx| cx.notify())];
        Doctor { report, outcome: None, repair_error: "".into(), accounts: None, accounts_error: "".into(), accounts_running: false, provider: ALL_PROVIDERS.into(), copied, _changes }
    }

    fn check(&mut self, cx: &mut Context<Doctor>) {
        (self.outcome, self.repair_error) = (None, "".into());
        self.report.update(cx, |report, cx| report.refetch(cx));
        cx.notify();
    }

    /// Answers once the store was checked again or the repair failed.
    fn repair(&mut self, id: RepairId, cx: &mut Context<Doctor>) -> Task<bool> {
        self.repair_error = "".into();
        cx.notify();
        let repaired = host::call(move |app| doctor_repair(app, vec![id]), cx);
        cx.spawn(async move |doctor, cx| {
            let answer = repaired.await;
            let _ = doctor.update(cx, |doctor, cx| {
                match answer {
                    Ok(done) => {
                        query::set(REPORT, done.report.clone(), cx);
                        doctor.outcome = Some(done);
                    }
                    Err(error) => doctor.repair_error = error.into(),
                }
                cx.notify();
            });
            true
        })
    }

    fn ask(doctor: &WeakEntity<Doctor>, repair: &Repair, window: &mut Window, cx: &mut App) {
        let question = Confirm {
            title: tr_with("Run {repair}?", &[("repair", &repair.title)], cx),
            description: Some(description_lines(&repair.description).join(" ").into()),
            label: tr("Run repair", cx),
            danger: destructive(repair),
            more: None,
        };
        let (doctor, id) = (doctor.clone(), repair.id);
        question.open(move |_, cx| doctor.update(cx, |doctor, cx| doctor.repair(id, cx)).unwrap_or_else(|_| Task::ready(true)), window, cx);
    }

    fn check_accounts(&mut self, cx: &mut Context<Doctor>) {
        if self.accounts_running {
            return;
        }
        (self.accounts, self.accounts_error, self.accounts_running) = (None, "".into(), true);
        cx.notify();
        let provider = provider_of(&self.provider);
        let checked = host::call(move |_| doctor_accounts(provider), cx);
        cx.spawn(async move |doctor, cx| {
            let answer = checked.await;
            let _ = doctor.update(cx, |doctor, cx| {
                doctor.accounts_running = false;
                match answer {
                    Ok(report) => doctor.accounts = Some(report),
                    Err(error) => doctor.accounts_error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn store(&self, window: &mut Window, cx: &mut Context<Doctor>) -> AnyElement {
        let error = self.report.error(cx).cloned();
        let mut rows: Vec<AnyElement> = error.clone().map(|error| note(words(error, "\n"), true, window, cx).into_any_element()).into_iter().collect();
        match self.report.data(cx).cloned() {
            Some(report) if !report.exists => rows.push(note(tr_with("No Agent store in {root} yet. Nothing to check.", &[("root", &report.root)], cx), false, window, cx).into_any_element()),
            Some(report) => {
                let (label, tone) = store_state(&report);
                let badge = state_badge("store-state", tr(label, cx), tone);
                rows.push(Row::new("store", tr("Store", cx)).badge(Some(badge)).description(store_line(&report)).status(Some(code(report.root.clone(), cx))).into_any_element());
                if !report.findings.is_empty() {
                    let lines = sorted_findings(&report.findings).into_iter().enumerate().map(|(at, finding)| {
                        let (label, tone) = severity(finding.severity);
                        line(at, tr(label, cx), tone).child(div().min_w_0().flex_1().child(words(finding.message.clone(), "\n"))).into_any_element()
                    });
                    let title = tr("Findings", cx);
                    let list = list("findings-list", title.clone(), lines.collect());
                    rows.push(Row::new("findings", title).child(list).into_any_element());
                }
            }
            None if error.is_none() => rows.push(note(tr("Checking the store…", cx), false, window, cx).into_any_element()),
            None => {}
        }
        let words = tr("Agent's store: the index of projects and sessions, each session's transcript, and the copies kept next to them. The check only reads it.", cx);
        let again = small("check-again", tr("Check again", cx), Variant::Ghost).loading(self.report.read(cx).loading).on_click(cx.listener(|doctor, _, _, cx| doctor.check(cx)));
        section("doctor-database", tr("Database", cx)).description(about(words, cx)).action(again).child(group(rows, cx)).into_any_element()
    }

    fn repairs(&self, report: &Report, window: &mut Window, cx: &mut Context<Doctor>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        if !self.repair_error.is_empty() {
            rows.push(note(words(self.repair_error.clone(), "\n"), true, window, cx).into_any_element());
        }
        if let Some(outcome) = &self.outcome {
            // What the last repair did, line by line as `Agent doctor` prints it, and why it stopped if it did.
            let lines = div().flex().flex_col().gap(px(4.)).children(outcome.lines.iter().map(|line| div().child(words(line.clone(), "\n"))));
            let lines = (!outcome.lines.is_empty()).then(|| note(lines, false, window, cx));
            let error = outcome.error.clone().map(|error| note(words(error, "\n"), true, window, cx));
            rows.push(div().id("last-repair").role(Role::Status).aria_label(tr("Last repair", cx)).children(lines).children(error).into_any_element());
        }
        if report.repairs.is_empty() {
            rows.push(note(tr("Nothing to repair.", cx), false, window, cx).into_any_element());
        }
        let row = |at: usize, repair: &Repair, cx: &App| {
            let lines = description_lines(&repair.description).into_iter().map(|line| div().child(words(line.to_string(), "\n")));
            let recommended = repair.recommended.then(|| state_badge(("recommended", at), tr("Recommended", cx), Tone::Info));
            Row::new(("repair", at), repair.title.clone()).badge(recommended).described(div().children(lines))
        };
        let (here, closed) = repair_groups(report);
        let doctor = cx.weak_entity();
        for (at, repair) in here.iter().enumerate() {
            let (doctor, asked) = (doctor.clone(), (*repair).clone());
            let button = small(("run", at), tr("Run", cx), if repair.recommended { Variant::Primary } else { Variant::Secondary })
                .name(tr_with("Run {repair}", &[("repair", &repair.title)], cx))
                .on_click(move |_, window, cx| Doctor::ask(&doctor, &asked, window, cx));
            rows.push(row(at, repair, cx).control(button).into_any_element());
        }
        for (at, repair) in closed.iter().enumerate() {
            let at = here.len() + at;
            let (copied, command) = (self.copied.clone(), report.command.clone());
            let label = tr(if copied.read(cx).now { "Copied" } else { "Copy command" }, cx);
            let button = small(("copy", at), label, Variant::Secondary)
                .name(tr_with("Copy the command for {repair}", &[("repair", &repair.title)], cx))
                .on_click(move |_, _, cx| copied.update(cx, |copied, cx| copied.copy(command.clone(), Duration::from_secs(2), cx)));
            let status = div().flex().flex_wrap().gap_x(px(4.)).child(tr("Quit Agent, then run in a terminal:", cx)).child(code(report.command.clone(), cx));
            rows.push(row(at, repair, cx).badge(Some(state_badge(("closed", at), tr("Needs Agent closed", cx), Tone::Neutral))).status(Some(status)).control(button).into_any_element());
        }
        let words = tr("Each repair copies what it changes first. Repairs of index.log run only while Agent is closed, from a terminal.", cx);
        section("doctor-repairs", tr("Repairs", cx)).description(about(words, cx)).child(group(rows, cx)).into_any_element()
    }

    fn accounts(&self, providers: &[String], cx: &mut Context<Doctor>) -> AnyElement {
        let result = self.accounts.as_ref();
        let status = result.map(|result| {
            let (label, tone) = accounts_state(result);
            div().flex().flex_wrap().items_center().gap(px(4.)).child(state_badge("accounts-state", tr(label, cx), tone)).child(code(accounts_command(result), cx))
        });
        let doctor = cx.weak_entity();
        let picker = (!providers.is_empty()).then(|| {
            let choices = std::iter::once(Choice::new(ALL_PROVIDERS, tr("All providers", cx))).chain(providers.iter().map(|id| Choice::new(id.clone(), id.clone())));
            let choose = move |value: &SharedString, _: &mut Window, cx: &mut App| {
                let _ = doctor.update(cx, |doctor, cx| {
                    doctor.provider = value.clone();
                    cx.notify();
                });
            };
            Select::new("provider", tr("Provider", cx), self.provider.clone()).options(choices.collect::<Vec<_>>()).on_change(choose).w(px(176.)).into_any_element()
        });
        let check = small("check-accounts", tr("Check accounts", cx), Variant::Secondary).loading(self.accounts_running).on_click(cx.listener(|doctor, _, _, cx| doctor.check_accounts(cx)));
        let secondary = look(cx).text_secondary;
        let error = (!self.accounts_error.is_empty()).then(|| text(div(), 400, 12., 16.).mt(px(12.)).text_color(secondary).child(words(self.accounts_error.clone(), "\n")));
        let lines = result.filter(|result| !result.lines.is_empty()).map(|result| {
            let lines = result.lines.iter().enumerate().map(|(at, answer)| {
                let (label, tone) = if answer.state == AccountState::Ok { ("OK", Tone::Success) } else { ("FAIL", Tone::Danger) };
                line(at, label.into(), tone)
                    .child(code(answer.account.clone(), cx).flex_none().max_w(px(320.)))
                    .child(div().min_w_0().flex_1().child(words(answer.detail.clone(), "\t")))
                    .into_any_element()
            });
            list("account-results", tr("Account results", cx), lines.collect())
        });
        let row = Row::new("saved-accounts", tr("Saved accounts", cx))
            .description(result.map_or_else(|| tr("Not checked yet.", cx), accounts_detail))
            .status(status)
            .control(controls(picker.into_iter().chain([check.into_any_element()])))
            .children(error)
            .children(lines);
        let words = tr("Runs agent doctor from the Agent CLI: each saved account is checked and answers in one line. It runs only when you ask.", cx);
        section("doctor-accounts", tr("Accounts", cx)).description(about(words, cx)).child(group(vec![row.into_any_element()], cx)).into_any_element()
    }
}

/// A line of a list with its badge first.
fn line(at: usize, label: SharedString, tone: Tone) -> Div {
    text(div(), 400, 12., 18.).flex().items_start().gap(px(8.)).child(state_badge(("line", at), label, tone))
}

fn list(id: &'static str, name: SharedString, lines: Vec<AnyElement>) -> impl IntoElement {
    div().id(id).role(Role::List).aria_label(name).mt(px(12.)).flex().flex_col().gap(px(8.)).children(lines)
}

impl Render for Doctor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Doctor>) -> impl IntoElement {
        let report = self.report.data(cx).cloned();
        let repairs = report.as_ref().filter(|report| report.exists).map(|report| self.repairs(report, window, cx));
        let providers = report.map(|report| report.providers.clone()).unwrap_or_default();
        selectable("doctor", div().flex().flex_col().gap(px(32.)).child(self.store(window, cx)).children(repairs).child(self.accounts(&providers, cx)))
    }
}
