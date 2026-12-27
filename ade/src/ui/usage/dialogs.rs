//! One model's details, and the prices the user sets for models no source priced. A price set here lives in this
//! device's storage and counts only for requests that had none: it never rewrites what a provider billed.

use std::collections::BTreeSet;
use std::rc::Rc;

use ade_host::usage::UsageTokens;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Hsla, Role, SharedString, Subscription, Window, div, px};

use super::chart::Chart;
use super::format;
use super::model::{Aliases, ModelTotals, Prices, Rates, parse_rate, provider_label, resolve_aliases};
use super::parts::{action, quiet, small};
use crate::look::{look, mix, page_width, text};
use crate::ui::kit::badge::{self, Badge};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::split_bar::{Segment, SplitBar};
use crate::ui::kit::tabular;
use crate::ui::settings::forms::Act;

pub fn segment(id: &str, label: impl Into<SharedString>, value: f64, color: Hsla) -> Segment {
    Segment { id: SharedString::from(id.to_string()), label: label.into(), value, color }
}

/// The kinds of tokens in shades of the text's color.
pub fn token_bar(id: &'static str, tokens: &UsageTokens, cx: &App) -> SplitBar {
    let look = look(cx);
    let ink = |share| mix(look.foreground, share, look.background);
    let segments = vec![
        segment("input", "Input", tokens.uncached_input as f64, ink(0.6)),
        segment("cache-read", "Cache read", tokens.cached_input as f64, ink(0.3)),
        segment("cache-write", "Cache write", tokens.cache_creation as f64, ink(0.72)),
        segment("output", "Output", tokens.output as f64, ink(1.)),
    ];
    share_bar(id, "Tokens by type", segments, false, cx)
}

pub fn share_bar(id: &'static str, title: &'static str, segments: Vec<Segment>, money: bool, cx: &App) -> SplitBar {
    let tag = format::tag(cx);
    let of = tag.clone();
    let value = move |value: f64| if money { format::usd(value, &tag) } else { format::compact(value, 1, &tag) };
    SplitBar::new(id, title, segments, value, move |share| format::percent(share, 1, &of))
}

/// A figure under its name, in the lists of totals.
pub fn stat(label: &'static str, value: String, cx: &App) -> impl IntoElement + use<> {
    let figure = text(div(), 500, 14., 20.).truncate().font_features(tabular()).text_color(look(cx).foreground).child(value.clone());
    div().id(label).role(Role::Definition).aria_label(format!("{label}: {value}")).flex().flex_col().min_w_0().gap(px(2.)).child(small(label, cx)).child(figure)
}

/// What the dialog of a model shows, made anew at each draw so that it follows what is read meanwhile.
pub struct ModelView {
    pub model: ModelTotals,
    pub chart: Chart,
    pub set_price: Act,
}

pub fn model(view: ModelView, dialog: &Handle, window: &Window, cx: &mut App) -> impl IntoElement + use<> {
    let ModelView { model, chart, set_price } = view;
    let tag = format::tag(cx);
    let of = &model.totals;
    let requests = |count: u32| format!("{} requests", format::count(count.into(), &tag));
    let cost = if model.cost_unknown { "Unpriced".into() } else { format!("{}{}", if model.cost_partial { "≥ " } else { "" }, format::usd(of.cost_usd, &tag)) };
    let stats = [
        ("Cost", cost),
        ("Tokens", format::tokens(of.total_tokens, &tag)),
        ("Share of tokens", format::share(model.token_share, &tag)),
        ("Cache hit rate", model.cache_hit_rate.map_or("None".into(), |rate| format::share(rate, &tag))),
        ("Per million tokens", model.cost_per_million.map_or("Unknown".into(), |cost| format::usd(cost, &tag))),
        ("Cache savings", of.savings_usd.map_or("Unavailable".into(), |savings| format::usd(savings, &tag))),
    ];
    let columns = if page_width(window, cx) >= 640. { 3 } else { 2 };
    let unpriced = (of.unpriced_records > 0).then(|| quiet(format!("{} have no billed cost and no catalog price, so their cost is unknown, not zero.", requests(of.unpriced_records)), cx));
    let custom = (of.custom_records > 0).then(|| div().flex().child(Badge::new("custom", format!("Custom price on {}", requests(of.custom_records))).tone(badge::Tone::Info)));
    let priced = (of.unpriced_records > 0 || of.custom_records > 0).then(|| {
        let label = if of.custom_records > 0 { "Change custom price" } else { "Set a price" };
        let dialog = dialog.clone();
        div().flex().child(action("set-price", label).on_click(move |_, window, cx| {
            dialog.close(window, cx);
            set_price(window, cx);
        }))
    });
    let under = format!("{} · {}", provider_label(&model.provider), requests(of.records));
    div().child(Header::new(dialog).title(model.model.clone()).child(quiet(under, cx).mt(px(4.)))).child(
        body().child(
            div()
                .flex()
                .flex_col()
                .gap(px(20.))
                .child(div().grid().grid_cols(columns).gap_x(px(24.)).gap_y(px(12.)).children(stats.map(|(label, value)| stat(label, value, cx))))
                .children(unpriced)
                .children(custom)
                .child(token_bar("model-tokens", &of.tokens, cx))
                .child(chart)
                .children(priced),
        ),
    )
}

const FIELDS: [&str; 4] = ["Input", "Output", "Cache read", "Cache write"];

type Save = Rc<dyn Fn(Prices, Aliases, &mut Window, &mut App)>;

/// The unpriced models of the window, and the prices set so far.
struct PriceForm {
    names: Vec<String>,
    model: String,
    prices: Prices,
    aliases: Aliases,
    target: Entity<InputState>,
    rates: [Entity<InputState>; 4],
    error: SharedString,
    save: Save,
    _fields: Vec<Subscription>,
}

/// A rate as JavaScript writes the number.
fn plain(rate: f64) -> String {
    rate.to_string()
}

impl PriceForm {
    fn new(models: &[ModelTotals], prices: Prices, aliases: Aliases, initial: Option<String>, save: Save, window: &mut Window, cx: &mut Context<PriceForm>) -> PriceForm {
        let mut seen = BTreeSet::new();
        let missing = models.iter().filter(|model| model.totals.unpriced_records > 0 || model.totals.custom_records > 0).map(|model| &model.model);
        let names: Vec<String> = missing.chain(prices.keys()).chain(aliases.keys()).chain(models.iter().map(|model| &model.model)).filter(|name| seen.insert(name.as_str())).cloned().collect();
        let model = initial.filter(|initial| names.contains(initial)).or_else(|| names.first().cloned()).unwrap_or_default();
        let target = cx.new(|cx| InputState::new(window, cx).placeholder("Target model ID"));
        let rates = FIELDS.map(|_| cx.new(|cx| InputState::new(window, cx).placeholder("0.00")));
        let mut fields = vec![cx.subscribe_in(&target, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.error = SharedString::default();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            _ => {}
        })];
        for rate in &rates {
            fields.push(cx.subscribe_in(rate, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit(window, cx);
                }
            }));
        }
        let mut form = PriceForm { names, model: String::new(), prices, aliases, target, rates, error: SharedString::default(), save, _fields: fields };
        form.pick(model, window, cx);
        form
    }

    fn pick(&mut self, model: String, window: &mut Window, cx: &mut Context<PriceForm>) {
        let rates = self.prices.get(&model).map(|rates| [rates.input, rates.output, rates.cache_read, rates.cache_write].map(plain)).unwrap_or_default();
        let target = self.aliases.get(&model).cloned().unwrap_or_default();
        self.target.update(cx, |field, cx| field.set_value(target, window, cx));
        for (field, rate) in self.rates.iter().zip(rates) {
            field.update(cx, |field, cx| field.set_value(rate, window, cx));
        }
        (self.model, self.error) = (model, SharedString::default());
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<PriceForm>) {
        let (mut prices, mut aliases) = (self.prices.clone(), self.aliases.clone());
        let target = self.target.read(cx).value().trim().to_string();
        if !target.is_empty() {
            aliases.insert(self.model.clone(), target);
            if !resolve_aliases(&aliases).contains_key(&self.model) {
                self.error = "Choose a different model. A mapping cannot lead back to itself.".into();
                return cx.notify();
            }
            prices.remove(&self.model);
            return (self.save)(prices, aliases, window, cx);
        }
        aliases.remove(&self.model);
        let rates = self.rates.each_ref().map(|field| parse_rate(&field.read(cx).value()));
        if let Some(at) = rates.iter().position(Option::is_none) {
            self.error = format!("{} needs a price in dollars per million tokens, such as 3 or 0.25. Nothing was saved.", FIELDS[at]).into();
            return cx.notify();
        }
        let [input, output, cache_read, cache_write] = rates.map(Option::unwrap_or_default);
        prices.insert(self.model.clone(), Rates { input, output, cache_read, cache_write });
        (self.save)(prices, aliases, window, cx);
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<PriceForm>) {
        let (mut prices, mut aliases) = (self.prices.clone(), self.aliases.clone());
        prices.remove(&self.model);
        aliases.remove(&self.model);
        (self.save)(prices, aliases, window, cx);
    }
}

impl Render for PriceForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<PriceForm>) -> impl IntoElement {
        if self.names.is_empty() {
            return quiet("Every model in this period has a cost, so there is nothing to price.", cx).into_any_element();
        }
        let options = self.names.iter().map(|name| {
            let label = match self.aliases.get(name) {
                Some(target) => format!("{name} → {target}"),
                None if self.prices.contains_key(name) => format!("{name} (custom)"),
                None => name.clone(),
            };
            Choice::new(name.clone(), label)
        });
        let (mapped, priced) = (self.aliases.contains_key(&self.model), self.prices.contains_key(&self.model));
        let mapping = !self.target.read(cx).value().trim().is_empty();
        let pick = cx.listener(|this, model: &SharedString, window, cx| this.pick(model.to_string(), window, cx));
        let removal = (mapped || priced).then(|| {
            let label = if mapped { "Remove mapping" } else { "Remove price" };
            Button::new("remove").variant(Variant::Ghost).label(label).on_click(cx.listener(|this, _, window, cx| this.remove(window, cx)))
        });
        let save = cx.listener(|this, _, window, cx| this.submit(window, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(Select::new("model", "Model", self.model.clone()).options(options).on_change(pick))
            .child(Input::new(&self.target, "Map to").muted(look(cx).text_secondary).labelled())
            .child(small("Map this ID to another model to combine usage and use its price. Leave blank to set rates for unpriced requests.", cx))
            .child(div().grid().grid_cols(2).gap(px(12.)).children(self.rates.iter().zip(FIELDS).map(|(field, label)| Input::new(field, label).muted(look(cx).text_secondary).labelled().disabled(mapping))))
            .child(text(div(), 400, 14., 20.).id("price-error").role(Role::Alert).min_h(px(20.)).text_color(look(cx).danger).child(self.error.clone()))
            .child(div().flex().justify_end().gap(px(8.)).children(removal).child(Button::new("save").label(if mapping { "Save mapping" } else { "Save price" }).on_click(save)))
            .into_any_element()
    }
}

/// Asks for prices and mappings, at `initial` when it is among the models. `save` gets all of them.
pub fn prices(models: &[ModelTotals], prices: Prices, aliases: Aliases, initial: Option<String>, save: impl Fn(Prices, Aliases, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let handle: Rc<std::cell::RefCell<Option<Handle>>> = Rc::default();
    let closes = handle.clone();
    let save: Save = Rc::new(move |prices, aliases, window, cx| {
        save(prices, aliases, window, cx);
        // After the form's own update, which this runs in.
        let handle = closes.borrow().clone();
        window.defer(cx, move |window, cx| {
            if let Some(handle) = handle {
                handle.close(window, cx);
            }
        });
    });
    let form = cx.new(|cx| PriceForm::new(models, prices, aliases, initial, save, window, cx));
    let dialog = Dialog::new(move |dialog, _, cx| {
        let under = quiet("Dollars per million tokens, for requests no provider billed and no catalog priced. Kept on this device.", cx).mt(px(4.));
        div().child(Header::new(dialog).title("Model prices").child(under)).child(body().child(form.clone()))
    });
    *handle.borrow_mut() = Some(dialog.name("Model prices").w(px(544.)).open(window, cx));
}
