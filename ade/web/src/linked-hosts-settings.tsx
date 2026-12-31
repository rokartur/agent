// Settings → Environments → Linked environments (HOST-05, HOST-09, HOST-10, HOST-11, HOST-15, HOST-16): the switch,
// the computers this one links to and those linked to it, as a list or a map, the dialogs that link, invite, rename
// and forget, an agent's request to link a computer, load balancing and pull request sharing. A pairing code typed
// here lives in this component's state while its dialog is open and goes to the app in one call; an invitation's code
// is shown once, in the dialog that made it. Ending a link never waits for the switch: Forget, Revoke and Cancel work
// while linked environments are off, and under a managed policy.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlItem, SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Confirm } from "./client-access-views";
import { EnvironmentIcon } from "./environment-icons";
import { useTranslation } from "./internationalization";
import {
  LINKED_HOSTS_QUERY,
  linkedHostsAddRoute,
  linkedHostsAnswerRequest,
  linkedHostsBalance,
  linkedHostsCancelInvite,
  linkedHostsCheck,
  linkedHostsDescribe,
  linkedHostsEnable,
  linkedHostsForget,
  linkedHostsInboundPr,
  linkedHostsInvite,
  linkedHostsLink,
  linkedHostsLinkBatch,
  linkedHostsPlace,
  linkedHostsRemoveRoute,
  linkedHostsReorderRoutes,
  linkedHostsRevokeInbound,
  linkedHostsSharePrs,
  linkedHostsWeigh,
  linkedHostsWithdrawSettings,
  useLinkedHosts,
  useLinkRequests,
  type Access,
  type Answer,
  type BatchReport,
  type InboundView,
  type InvitationTicket,
  type LinkView,
  type LinkedHostsView,
  type Pr,
  type RequestView,
} from "./linked-hosts-ipc";
import { LinkedMap } from "./linked-hosts-map";
import {
  DEFAULT_ACCESS,
  LOCAL_NODE,
  ended,
  forgottenNotice,
  linkedNotice,
  requestOutcome,
  requestTitle,
  severalDraft,
  type MapNode,
  type Tone,
} from "./linked-hosts-model";
import { LinkedSessions } from "./linked-hosts-session";
import {
  Balancing,
  InboundRow,
  InvitationCode,
  InvitationRow,
  InviteForm,
  LinkForm,
  LinkRow,
  LinkSeveralForm,
  LinkedSwitch,
  Part,
  PrSharingPart,
  RequestCard,
  RequestForm,
  forgetNote,
  revokeNote,
  type InviteDraft,
  type LinkDraft,
} from "./linked-hosts-views";

/** What a dialog of this part asks or shows. */
type Asked =
  | { kind: "link"; draft: LinkDraft }
  | { kind: "invite"; draft: InviteDraft }
  | { kind: "code"; ticket: InvitationTicket }
  | { kind: "several"; text: string; access: Access; pr: Pr; report: BatchReport | null }
  | { kind: "describe"; link: LinkView; name: string; icon: string }
  | { kind: "forget"; link: LinkView }
  | { kind: "revoke"; inbound: InboundView }
  | { kind: "off" }
  | { kind: "request"; request: RequestView }
  | { kind: "sessions"; link: LinkView };

type Notice = { tone: Tone; text: string };

/** The Link dialog as it opens: empty, or for a computer known by name and perhaps by address. */
export function linkDraft(known: Partial<Pick<LinkDraft, "address" | "name" | "access" | "pr">> = {}): LinkDraft {
  return {
    address: known.address ?? "",
    code: "",
    access: known.access ?? DEFAULT_ACCESS,
    pr: known.pr ?? "off",
    back: false,
    backAccess: DEFAULT_ACCESS,
    name: known.name ?? "",
  };
}

/** The Link dialog for a computer of the list or the map: one this computer linked to before, by its address, or one
 * linked to this computer, by its name. */
export function draftFor(view: Pick<LinkedHostsView, "links">, node: Pick<MapNode, "id" | "label"> | null): LinkDraft {
  if (!node) return linkDraft();
  const link = view.links.find((each) => each.id === node.id);
  if (link)
    return linkDraft({ address: link.routes[0]?.origin ?? "", name: link.label, access: link.access, pr: link.pr });
  return linkDraft({ name: node.label });
}

/** The answer a request's dialog sends: the link picked, or the computer linked now. */
export function answerOf(existing: string, draft: LinkDraft): Answer {
  return existing
    ? { kind: "existing", link: existing }
    : {
        kind: "link",
        address: draft.address.trim(),
        code: draft.code.trim(),
        access: draft.access,
        pr: draft.pr,
        back: draft.back ? draft.backAccess : null,
      };
}

/** What turning linked environments off ends, asked before it is done. */
export function offNote(view: Pick<LinkedHostsView, "links" | "inbound">): string {
  const out = view.links.filter((link) => !ended(link)).length;
  const into = view.inbound.length;
  const parts = [
    out ? `agents here stop working on ${out} linked ${out === 1 ? "computer" : "computers"}` : "",
    into ? `${into} ${into === 1 ? "computer linked to this one is" : "computers linked to this one are"} refused` : "",
  ].filter(Boolean);
  return `Until it is on again, ${parts.join(", and ")}. The links stay, and can be forgotten or revoked at any time.`;
}

/** Settings → Environments → Linked environments. */
export function LinkedHostsSettings() {
  const t = useTranslation();
  const client = useQueryClient();
  const state = useLinkedHosts();
  const view = state.data;
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState<Notice | null>(null);
  const [shownAs, setShownAs] = useState<"list" | "map">("list");
  const [routes, setRoutes] = useState<Record<string, { text: string; error: string }>>({});
  const [selected, setSelected] = useState<ReadonlySet<string>>(() => new Set());
  const [focus, setFocus] = useState<string | null>(null);
  const [asked, setAsked] = useState<Asked | null>(null);
  const [askedError, setAskedError] = useState("");
  const [copied, setCopied] = useState("");
  const placement = useQuery({
    queryKey: [...LINKED_HOSTS_QUERY, "place", state.dataUpdatedAt],
    queryFn: linkedHostsPlace,
    enabled: !!view?.enabled && view.balancing,
    placeholderData: keepPreviousData,
  });

  const show = (next: LinkedHostsView) => client.setQueryData(LINKED_HOSTS_QUERY, next);
  const reread = () => void client.invalidateQueries({ queryKey: LINKED_HOSTS_QUERY, exact: true });
  /** Runs a call that answers with the view as it is now; its error goes where `fail` puts it. */
  const run = async (work: () => Promise<LinkedHostsView>, fail: (message: string) => void = setError) => {
    setBusy(true);
    try {
      show(await work());
      fail("");
      return true;
    } catch (failure) {
      fail(String(failure));
      reread();
      return false;
    } finally {
      setBusy(false);
    }
  };
  /** Runs a call that answers with something else, then reads the view again. */
  const call = async <T,>(work: () => Promise<T>, fail: (message: string) => void = setError): Promise<T | null> => {
    setBusy(true);
    try {
      const done = await work();
      fail("");
      return done;
    } catch (failure) {
      fail(String(failure));
      return null;
    } finally {
      setBusy(false);
      reread();
    }
  };
  const open = (next: Asked | null) => {
    setAsked(next);
    setAskedError("");
    setCopied("");
  };
  const close = () => {
    if (!busy) open(null);
  };

  if (!view) {
    return (
      <p role={state.isError ? "alert" : "status"} className="text-sm text-secondary">
        {state.isError ? String(state.error) : "Reading linked environments…"}
      </p>
    );
  }

  const here = view.name || "this computer";
  const toggle = (enabled: boolean) => {
    setNotice(null);
    if (!enabled && (view.inbound.length || view.links.some((link) => !ended(link)))) open({ kind: "off" });
    else void run(() => linkedHostsEnable(enabled));
  };
  const check = async () => {
    setChecking(true);
    try {
      show(await linkedHostsCheck());
      setError("");
    } catch (failure) {
      setError(String(failure));
    } finally {
      setChecking(false);
    }
  };
  const link = async (draft: LinkDraft) => {
    const result = await call(
      () =>
        linkedHostsLink(
          draft.address.trim(),
          draft.code.trim(),
          draft.access,
          draft.pr,
          draft.back ? draft.backAccess : null,
        ),
      setAskedError,
    );
    if (!result) return;
    setNotice(linkedNotice(result, here, draft.back));
    open(null);
  };
  const invite = async (draft: InviteDraft) => {
    const ticket = await call(
      () => linkedHostsInvite(draft.label.trim(), draft.access, draft.pr, draft.settings),
      setAskedError,
    );
    if (ticket) open({ kind: "code", ticket });
  };
  const linkSeveral = async (text: string, access: Access, pr: Pr) => {
    const report = await call(() => linkedHostsLinkBatch(text, access, pr), setAskedError);
    if (report) setAsked((now) => (now?.kind === "several" ? { ...now, report } : now));
  };
  const describe = async (id: string, name: string, icon: string) => {
    if (await run(() => linkedHostsDescribe(id, name.trim(), icon), setAskedError)) open(null);
  };
  const forget = async (gone: LinkView) => {
    const forgotten = await call(() => linkedHostsForget(gone.id), setAskedError);
    if (!forgotten) return;
    setNotice(forgottenNotice(forgotten));
    setSelected((now) => new Set([...now].filter((id) => id !== gone.id)));
    setFocus((now) => (now === gone.id ? null : now));
    open(null);
  };
  const revoke = async (inbound: InboundView) => {
    if (!(await run(() => linkedHostsRevokeInbound(inbound.id), setAskedError))) return;
    setNotice({ tone: "success", text: `Revoked ${inbound.label}. Agents there no longer work here.` });
    setFocus((now) => (now === `in:${inbound.id}` ? null : now));
    open(null);
  };
  const turnOff = async () => {
    if (await run(() => linkedHostsEnable(false), setAskedError)) open(null);
  };
  const decline = (request: RequestView) =>
    void call(() => linkedHostsAnswerRequest(request.id, { kind: "decline" })).then(() =>
      client.invalidateQueries({ queryKey: [...LINKED_HOSTS_QUERY, "requests"] }),
    );
  const routeOf = (id: string) => routes[id] ?? { text: "", error: "" };
  const setRoute = (id: string, route: { text: string; error: string }) =>
    setRoutes((now) => ({ ...now, [id]: route }));
  const addRoute = async (id: string) => {
    const text = routeOf(id).text.trim();
    if (
      await run(
        () => linkedHostsAddRoute(id, text),
        (message) => setRoute(id, { text, error: message }),
      )
    )
      setRoute(id, { text: "", error: "" });
  };
  const moveRoute = (each: LinkView, origin: string, by: -1 | 1) => {
    const order = each.routes.map((route) => route.origin);
    const at = order.indexOf(origin);
    const to = at + by;
    if (at < 0 || to < 0 || to >= order.length) return;
    [order[at], order[to]] = [order[to] as string, order[at] as string];
    void run(() => linkedHostsReorderRoutes(each.id, order));
  };
  const openLink = (node: Pick<MapNode, "id" | "label"> | null) => {
    setNotice(null);
    open({ kind: "link", draft: draftFor(view, node) });
  };
  const openSeveral = (ids: readonly string[]) => {
    setNotice(null);
    open({ kind: "several", text: severalDraft(view, ids), access: DEFAULT_ACCESS, pr: "off", report: null });
  };

  const linkRow = (each: LinkView) => (
    <LinkRow
      key={each.id}
      link={each}
      view={view}
      busy={busy}
      route={routeOf(each.id).text}
      routeError={routeOf(each.id).error}
      onRouteText={(text) => setRoute(each.id, { text, error: "" })}
      onAddRoute={() => void addRoute(each.id)}
      onRemoveRoute={(origin) => void run(() => linkedHostsRemoveRoute(each.id, origin))}
      onMoveRoute={(origin, by) => moveRoute(each, origin, by)}
      onPr={(pr) => void run(() => linkedHostsSharePrs(each.id, pr))}
      onDescribe={() =>
        open({ kind: "describe", link: each, name: each.label === each.own_label ? "" : each.label, icon: each.icon })
      }
      onSessions={() => open({ kind: "sessions", link: each })}
      onRelink={() => openLink(each)}
      onForget={() => open({ kind: "forget", link: each })}
    />
  );
  const inboundRow = (inbound: InboundView) => (
    <InboundRow
      key={inbound.id}
      inbound={inbound}
      view={view}
      busy={busy}
      onPr={(pr) => void run(() => linkedHostsInboundPr(inbound.id, pr))}
      onWithdraw={() => void run(() => linkedHostsWithdrawSettings(inbound.id))}
      onRevoke={() => open({ kind: "revoke", inbound })}
    />
  );
  const focusLink = view.links.find((each) => each.id === focus);
  const focusInbound = view.inbound.filter(
    (inbound) =>
      focus === `in:${inbound.id}` ||
      (!!focusLink && !!inbound.environment && inbound.environment === focusLink.environment),
  );
  const details =
    focus && focus !== LOCAL_NODE && (focusLink || focusInbound.length) ? (
      <ul aria-label="Details" className="flex flex-col divide-y divide-border rounded-lg border border-border">
        {focusLink && linkRow(focusLink)}
        {focusInbound.map(inboundRow)}
      </ul>
    ) : null;
  const pending = view.requests.filter((request) => request.state === "pending");
  const anything = view.links.length + view.inbound.length + view.invitations.length > 0;
  const off = busy || !view.enabled;

  return (
    // The id is where Settings search for "Linked environments" scrolls to.
    <section id="linked-environments" aria-label={t("Linked environments")} className="grid max-w-3xl min-w-0 gap-5">
      <LinkedSwitch view={view} busy={busy} onToggle={toggle} />
      {notice && (
        <p
          role="status"
          className={`text-sm break-words ${notice.tone === "warning" ? "text-warning" : "text-secondary"}`}
        >
          {notice.text}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}

      {pending.length > 0 && (
        <Part
          title="Requests from agents"
          description="An agent asked to work on another computer. It never sees a pairing code: you link the computer here, or decline."
        >
          <div className="grid gap-2">
            {pending.map((request) => (
              <RequestCard
                key={request.id}
                request={request}
                busy={busy}
                error=""
                reviewable={view.enabled}
                onReview={() => open({ kind: "request", request })}
                onDecline={() => decline(request)}
              />
            ))}
          </div>
        </Part>
      )}

      {(view.enabled || anything) && (
        <Part
          title={t("Computers")}
          description={
            view.enabled
              ? `Each link ends after ${view.link_days} days unused, on both computers. Links do not chain: a computer linked to one linked here gets nothing here.`
              : "Off: these links wait, and no computer is reached or answered. Forget or revoke any of them here at any time."
          }
          control={
            <div className="flex flex-wrap items-center justify-end gap-2">
              <Button
                size="sm"
                variant="ghost"
                disabled={off || checking || !view.links.length}
                onClick={() => void check()}
              >
                {checking ? t("Checking…") : "Check now"}
              </Button>
              <Button
                size="sm"
                variant="secondary"
                disabled={off || !view.sharing.on}
                title={
                  view.sharing.on
                    ? undefined
                    : "Turn on client access first: other computers reach this one through it."
                }
                onClick={() =>
                  open({ kind: "invite", draft: { label: "", access: DEFAULT_ACCESS, pr: "off", settings: false } })
                }
              >
                Invite…
              </Button>
              <Button size="sm" variant="secondary" disabled={off} onClick={() => openSeveral([])}>
                Link several…
              </Button>
              <Button size="sm" variant="primary" disabled={off} onClick={() => openLink(null)}>
                Link…
              </Button>
            </div>
          }
        >
          <SegmentedControlRoot
            label="Show computers as"
            options={[
              { value: "list", label: t("List") },
              { value: "map", label: "Map" },
            ]}
            value={shownAs}
            onValueChange={(next) => setShownAs(next === "map" ? "map" : "list")}
          >
            <SegmentedControlList
              renderItem={(option) => (
                <SegmentedControlItem key={option.value} option={option} className="text-secondary" />
              )}
            />
          </SegmentedControlRoot>
          {shownAs === "map" ? (
            <LinkedMap
              view={view}
              locked={!view.enabled}
              selected={selected}
              focus={focus}
              onFocus={setFocus}
              onSelect={(ids) => setSelected(new Set(ids))}
              onLink={openLink}
              onLinkSeveral={openSeveral}
              details={details}
            />
          ) : (
            <div className="grid gap-4">
              <div className="grid gap-1">
                <h3 className="text-xs font-medium text-secondary">Linked from here</h3>
                {view.links.length ? (
                  <ul
                    aria-label="Linked from here"
                    className="flex flex-col divide-y divide-border rounded-lg border border-border"
                  >
                    {view.links.map(linkRow)}
                  </ul>
                ) : (
                  <p className="text-sm text-secondary">No computer yet. Link one with a pairing code made on it.</p>
                )}
              </div>
              <div className="grid gap-1">
                <h3 className="text-xs font-medium text-secondary">Linked to this computer</h3>
                {view.inbound.length || view.invitations.length ? (
                  <ul
                    aria-label="Linked to this computer"
                    className="flex flex-col divide-y divide-border rounded-lg border border-border"
                  >
                    {view.inbound.map(inboundRow)}
                    {view.invitations.map((invitation) => (
                      <InvitationRow
                        key={invitation.id}
                        invitation={invitation}
                        view={view}
                        busy={busy}
                        onCancel={() => void run(() => linkedHostsCancelInvite(invitation.id))}
                      />
                    ))}
                  </ul>
                ) : (
                  <p className="text-sm text-secondary">
                    No computer. Invite one: it links with a code made here, and shows under Authorized clients too.
                  </p>
                )}
              </div>
            </div>
          )}
        </Part>
      )}

      {view.enabled && (
        <Balancing
          view={view}
          placement={placement.data ?? null}
          busy={busy}
          onToggle={(enabled) => void run(() => linkedHostsBalance(enabled))}
          onWeigh={(id, weight) => void run(() => linkedHostsWeigh(id, weight))}
        />
      )}
      {view.enabled && <PrSharingPart view={view} />}

      {asked && (
        <Dialog open onOpenChange={(shown) => !shown && close()}>
          <DialogPopup className={asked.kind === "sessions" ? "w-[40rem] max-w-[94vw]" : "w-[32rem] max-w-[94vw]"}>
            {asked.kind === "link" && (
              <>
                <DialogHeader
                  title={asked.draft.name ? `Link ${asked.draft.name}` : "Link a computer"}
                  description={`Agents on ${here} can then launch, message and wait on sessions there, within the access you pick.`}
                />
                <DialogBody>
                  <LinkForm
                    view={view}
                    draft={asked.draft}
                    busy={busy}
                    error={askedError}
                    onDraft={(draft) => setAsked({ kind: "link", draft })}
                    onSubmit={() => void link(asked.draft)}
                    onCancel={close}
                  />
                </DialogBody>
              </>
            )}
            {asked.kind === "invite" && (
              <>
                <DialogHeader
                  title="Invite a computer"
                  description={`A one-time code another computer links to ${here} with, for no more than the access you pick.`}
                />
                <DialogBody>
                  <InviteForm
                    view={view}
                    draft={asked.draft}
                    busy={busy}
                    error={askedError}
                    onDraft={(draft) => setAsked({ kind: "invite", draft })}
                    onSubmit={() => void invite(asked.draft)}
                    onCancel={close}
                  />
                </DialogBody>
              </>
            )}
            {asked.kind === "code" && (
              <>
                <DialogHeader title={asked.ticket.label ? `Pairing code for ${asked.ticket.label}` : "Pairing code"} />
                <DialogBody>
                  <InvitationCode
                    ticket={asked.ticket}
                    view={view}
                    copied={copied}
                    onCopy={(text) => void copyCode(text, setCopied, setAskedError)}
                    onDone={() => open(null)}
                  />
                  {askedError && (
                    <p role="alert" className="mt-2 text-sm text-danger">
                      {askedError}
                    </p>
                  )}
                </DialogBody>
              </>
            )}
            {asked.kind === "several" && (
              <>
                <DialogHeader
                  title="Link several computers"
                  description="Make a pairing code on each computer first. Each line links one; a line that fails leaves the others linked."
                />
                <DialogBody>
                  <LinkSeveralForm
                    view={view}
                    text={asked.text}
                    access={asked.access}
                    pr={asked.pr}
                    busy={busy}
                    error={askedError}
                    report={asked.report}
                    onText={(text) => setAsked({ ...asked, text, report: null })}
                    onAccess={(access) => setAsked({ ...asked, access })}
                    onPr={(pr) => setAsked({ ...asked, pr })}
                    onSubmit={() => void linkSeveral(asked.text, asked.access, asked.pr)}
                    onCancel={close}
                  />
                </DialogBody>
              </>
            )}
            {asked.kind === "describe" && (
              <>
                <DialogHeader
                  title={t("Rename {name}", { name: asked.link.label })}
                  description="A name and an icon on this computer. That computer keeps its own name."
                />
                <DialogBody>
                  <DescribeForm
                    icons={view.icons}
                    placeholder={asked.link.own_label || asked.link.label}
                    name={asked.name}
                    icon={asked.icon}
                    busy={busy}
                    error={askedError}
                    onName={(name) => setAsked({ ...asked, name })}
                    onIcon={(icon) => setAsked({ ...asked, icon })}
                    onSubmit={() => void describe(asked.link.id, asked.name, asked.icon)}
                    onCancel={close}
                  />
                </DialogBody>
              </>
            )}
            {asked.kind === "forget" && (
              <>
                <DialogHeader title={`Forget ${asked.link.label}?`} />
                <DialogBody>
                  <Confirm
                    note={forgetNote(asked.link)}
                    action={busy ? "Forgetting…" : "Forget"}
                    danger
                    busy={busy}
                    error={askedError}
                    onConfirm={() => void forget(asked.link)}
                    onCancel={close}
                  />
                </DialogBody>
              </>
            )}
            {asked.kind === "revoke" && (
              <>
                <DialogHeader title={`Revoke ${asked.inbound.label}?`} />
                <DialogBody>
                  <Confirm
                    note={revokeNote(asked.inbound)}
                    action={busy ? "Revoking…" : "Revoke"}
                    danger
                    busy={busy}
                    error={askedError}
                    onConfirm={() => void revoke(asked.inbound)}
                    onCancel={close}
                  />
                </DialogBody>
              </>
            )}
            {asked.kind === "off" && (
              <>
                <DialogHeader title="Turn off linked environments?" />
                <DialogBody>
                  <Confirm
                    note={offNote(view)}
                    action={busy ? "Turning off…" : "Turn off"}
                    danger
                    busy={busy}
                    error={askedError}
                    onConfirm={() => void turnOff()}
                    onCancel={close}
                  />
                </DialogBody>
              </>
            )}
            {asked.kind === "request" && (
              <RequestDialogBody
                view={view}
                request={asked.request}
                onDone={(answered) => {
                  if (answered) setNotice({ tone: "success", text: requestOutcome(answered) });
                  open(null);
                }}
              />
            )}
            {asked.kind === "sessions" && (
              <>
                <DialogHeader
                  title={`Sessions on ${asked.link.label}`}
                  description="Read only, as that computer sends them. Agents here work there through their own tools, within the link's access."
                />
                <DialogBody>
                  <LinkedSessions link={asked.link} />
                </DialogBody>
              </>
            )}
          </DialogPopup>
        </Dialog>
      )}
    </section>
  );
}

async function copyCode(text: string, copied: (text: string) => void, fail: (message: string) => void) {
  try {
    await navigator.clipboard.writeText(text);
    copied(text);
    fail("");
  } catch {
    fail("Could not copy. Select the code and copy it yourself.");
  }
}

/** A linked computer's name and icon on this computer. */
function DescribeForm({
  icons,
  placeholder,
  name,
  icon,
  busy,
  error,
  onName,
  onIcon,
  onSubmit,
  onCancel,
}: {
  icons: readonly string[];
  placeholder: string;
  name: string;
  icon: string;
  busy: boolean;
  error: string;
  onName: (name: string) => void;
  onIcon: (icon: string) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  return (
    <form
      className="grid gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <Input
        label={t("Name")}
        description="Empty, it shows the name that computer gives itself."
        placeholder={placeholder}
        autoFocus
        maxLength={64}
        value={name}
        disabled={busy}
        onChange={(event) => onName(event.target.value)}
      />
      <div role="radiogroup" aria-label="Icon" className="flex flex-wrap gap-1">
        {icons.map((each) => (
          <button
            key={each || "default"}
            type="button"
            role="radio"
            aria-checked={icon === each}
            aria-label={each || "Default icon"}
            disabled={busy}
            onClick={() => onIcon(each)}
            className="rounded-md border border-transparent p-2 hover:bg-surface-muted aria-checked:border-accent aria-checked:bg-surface-muted focus-visible:outline-2 focus-visible:outline-accent"
          >
            <EnvironmentIcon name={each} fallback="desktop" />
          </button>
        ))}
      </div>
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy}>
          {busy ? t("Saving…") : t("Save")}
        </Button>
      </div>
    </form>
  );
}

/** The dialog body that answers an agent's request: a link this computer has, or a computer linked now. It keeps its
 * own state, so the settings and a session's card open the same one. */
function RequestDialogBody({
  view,
  request,
  onDone,
}: {
  view: LinkedHostsView;
  request: RequestView;
  /** The request as answered, or nothing when the owner closed it. */
  onDone: (answered: RequestView | null) => void;
}) {
  const client = useQueryClient();
  const [existing, setExisting] = useState("");
  const [draft, setDraft] = useState(() =>
    linkDraft({ address: request.address, name: request.name, access: request.access }),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submit = async () => {
    setBusy(true);
    try {
      const answered = await linkedHostsAnswerRequest(request.id, answerOf(existing, draft));
      setError("");
      onDone(answered);
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy(false);
      void client.invalidateQueries({ queryKey: LINKED_HOSTS_QUERY, exact: true });
      void client.invalidateQueries({ queryKey: [...LINKED_HOSTS_QUERY, "requests"] });
    }
  };
  return (
    <>
      <DialogHeader
        title={requestTitle(request)}
        description="The agent gets the computer you link, within the access you pick and never more than its own mode. It never sees the code."
      />
      <DialogBody>
        <RequestForm
          view={view}
          request={request}
          existing={existing}
          draft={draft}
          busy={busy}
          error={error}
          onExisting={setExisting}
          onDraft={setDraft}
          onSubmit={() => void submit()}
          onCancel={() => {
            if (!busy) onDone(null);
          }}
        />
      </DialogBody>
    </>
  );
}

/** An agent's requests to link a computer, under its session: each card, answered here or in the settings. */
export function LinkRequests({ session }: { session: string }) {
  const client = useQueryClient();
  const requests = useLinkRequests(session);
  // Read once the card shows, then as the app says it changed: never on a timer, in every session's tab.
  const hosts = useLinkedHosts({ poll: false });
  const [answering, setAnswering] = useState<RequestView | null>(null);
  const [busy, setBusy] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const view = hosts.data;
  if (!requests.data?.length || !view) return null;
  const decline = async (request: RequestView) => {
    setBusy(true);
    try {
      await linkedHostsAnswerRequest(request.id, { kind: "decline" });
      setErrors((now) => ({ ...now, [request.id]: "" }));
    } catch (failure) {
      setErrors((now) => ({ ...now, [request.id]: String(failure) }));
    } finally {
      setBusy(false);
      void client.invalidateQueries({ queryKey: [...LINKED_HOSTS_QUERY, "requests"] });
      void client.invalidateQueries({ queryKey: LINKED_HOSTS_QUERY, exact: true });
    }
  };
  return (
    // Above the composer, as wide as the thread's other banners.
    <section aria-label="Requests to link a computer" className="mx-auto grid w-full max-w-3xl gap-2 px-3 pb-2">
      {requests.data.map((request) => (
        <RequestCard
          key={request.id}
          request={request}
          busy={busy}
          error={errors[request.id] ?? ""}
          reviewable={view.enabled}
          onReview={() => setAnswering(request)}
          onDecline={() => void decline(request)}
        />
      ))}
      {answering && (
        <Dialog open onOpenChange={(shown) => !shown && setAnswering(null)}>
          <DialogPopup className="w-[32rem] max-w-[94vw]">
            <RequestDialogBody view={view} request={answering} onDone={() => setAnswering(null)} />
          </DialogPopup>
        </Dialog>
      )}
    </section>
  );
}
