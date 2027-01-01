import { ChoiceSelect } from "./choice-select";
import { ConfirmBar, useConfirmed } from "./forge-parts";
import { forgeSettings, forgeGit, type Provider } from "./forge-ipc";
import { hostCloneUrl, PROVIDERS, publishHosts } from "./forge-offers";
// Add project, T3 Code's palette page for it: New project, Local folder, Git URL and GitHub repository, the folder
// browser with matching, Tab completion and the native chooser, and clones that run on after the palette closes. It
// registers the project and hands its path to `added`; trust and sessions stay with the caller.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { Kbd } from "@rokartur/ui/kbd";
import { RowLight } from "@rokartur/ui/row-light";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { HotkeysProvider, useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { cn } from "cn";
import { useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import type { IconName } from "../icons";
import "./add-project.css";
import { CLONES_KEY, notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { environmentWslDistros } from "./environment-ipc";
import { useTranslation } from "./internationalization";
import * as ipc from "./project-sources-ipc";
import {
  appendBrowsePathSegment,
  fileManagerName,
  filterFilesystemBrowseEntries,
  filterPinnedBrowseEntries,
  filterSourceItems,
  getAddProjectInitialQuery,
  getCloneDestinationBrowsePath,
  getCloneDestinationForPickedFolder,
  getCloneDestinationPath,
  getCloneDirectoryPath,
  getFilesystemBrowsePath,
  getFilesystemBrowseTabCompletion,
  getNewProjectPathPreview,
  githubIncompleteOwnerRepositoryMessage,
  hasTrailingPathSeparator,
  isExplicitRelativePath,
  isMacPlatform,
  isUnrepresentablePickedProjectPath,
  isUnsupportedWindowsProjectPath,
  isWindowsPlatform,
  wslPickerRoot,
  moveHighlight,
  newProjectFolderName,
  normalizePastedCloneUrl,
  resolvePastedPath,
  resolveProjectPathForDispatch,
  SETUP_FALLBACK_HINT,
  sortBrowseEntries,
  sourceItems,
  type BrowseEntry,
  type RemoteSource,
  type SourceId,
  type SourceItem,
} from "./project-sources-model";

export type AddedInfo = { source: "new" | "folder" | "clone"; cloning: boolean };

export type AddProjectProps = {
  /** Closes the palette: a press outside it, or after a project was added. */
  close: () => void;
  /** Leaves Add project the way it came: Escape, Backspace or Back on the sources list. */
  back: () => void;
  /** The project at `path` is registered; open it. The palette closes once this resolves. */
  added: (path: string, info?: AddedInfo) => Promise<void>;
  /** The active project's folder, which `./` and `../` paths are under. */
  cwd?: string | null;
  /** Where "Setup Required" leads; without it the button only explains. */
  openSourceControlSettings?: () => void;
};

/** The page of the palette: the sources list, or one of the flows a source starts. */
export type Flow =
  | { kind: "sources" }
  | { kind: "folder" }
  | { kind: "new" }
  | { kind: "repository"; source: RemoteSource }
  | {
      kind: "confirm";
      source: RemoteSource;
      remoteUrl: string;
      /** `owner/name` from the GitHub lookup. */
      repository: string | null;
      /** What the summary shows: the repository's name or the typed URL, and its address. */
      title: string;
      address: string;
      directoryName: string;
    };

export type Row =
  | { key: string; kind: "source"; item: SourceItem; disabled: boolean }
  | { key: string; kind: "existing"; disabled: false }
  | { key: string; kind: "up"; disabled: false }
  | { key: string; kind: "folder"; entry: BrowseEntry; disabled: false };

const ROW_HEIGHT = 32;
const TALL_ROW_HEIGHT = 48;
const LIST_PADDING = 8;
const GROUP_LABEL_HEIGHT = 28;
const SOURCE_ICONS: Partial<Record<SourceId, IconName>> = {
  new: "git-branch",
  folder: "folder-plus",
  url: "globe",
  github: "github",
};
const PICKED_WHITESPACE =
  "This folder's name ends in whitespace, which project paths cannot keep. Rename the folder, then choose it again.";

export function AddProject(props: AddProjectProps) {
  // Exclusive: the window's own shortcuts wait while the palette has the keyboard.
  return (
    <HotkeysProvider scope="add-project" exclusive>
      <AddProjectPalette {...props} />
    </HotkeysProvider>
  );
}

function browseQuery(directoryPath: string, cwd: string | null) {
  return {
    queryKey: ["project-browse", directoryPath, cwd] as const,
    queryFn: () => ipc.browse(directoryPath, cwd),
    retry: false,
    staleTime: 2_000,
  };
}

function AddProjectPalette({ close, back, added, cwd = null, openSourceControlSettings }: AddProjectProps) {
  const t = useTranslation();
  const queryClient = useQueryClient();
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const baseId = useId();
  const [flow, setFlow] = useState<Flow>({ kind: "sources" });
  const [query, setQuery] = useState("");
  // The sources query a flow was opened from; going back brings it back.
  const [parentQuery, setParentQuery] = useState("");
  const [highlightKey, setHighlightKey] = useState<string | null>(null);
  // A page opens with nothing highlighted, and typing clears the highlight, until an arrow key or the pointer moves it.
  const highlightCleared = useRef(true);
  // The row whose folder loads before the palette moves into it.
  const [pendingKey, setPendingKey] = useState<string | null>(null);
  const navigation = useRef(0);
  const lookupGeneration = useRef(0);
  const [lookingUp, setLookingUp] = useState(false);
  // State lags a render behind, so a repeated Enter could start a second add.
  const submitting = useRef(false);
  const [opening, setOpening] = useState(false);
  const navigatorPlatform = typeof navigator === "undefined" ? "" : navigator.platform || navigator.userAgent;
  const mac = isMacPlatform(navigatorPlatform);

  const info = useQuery({ queryKey: ["project-sources-info"], queryFn: ipc.sourcesInfo, staleTime: Infinity });
  const platform = info.data?.platform ?? "";
  const hosts = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings, retry: false });
  const destinations = publishHosts(hosts.data);
  const [publishTo, setPublishTo] = useState<Provider | null>(null);
  const [createdPath, setCreatedPath] = useState("");
  const publishing = useConfirmed();
  const github = useQuery({
    queryKey: ["project-github-status"],
    queryFn: ipc.githubStatus,
    staleTime: 60_000,
    retry: false,
  });

  const distros = useQuery({
    queryKey: ["environment-wsl-distros"],
    queryFn: environmentWslDistros,
    enabled: flow.kind === "folder" && isWindowsPlatform(platform),
    retry: false,
  });
  const wslRoot = wslPickerRoot(platform, distros.data ?? []);
  const pathFlow = flow.kind === "folder" || flow.kind === "confirm";
  const trimmed = query.trim();
  const browsePath = getFilesystemBrowsePath(query, platform, pathFlow);
  const isBrowsing = browsePath.isBrowsing;
  const relativeNeedsProject = isBrowsing && isExplicitRelativePath(trimmed) && !cwd;
  const listingEnabled = isBrowsing && browsePath.directoryPath.length > 0 && !relativeNeedsProject;
  const listing = useQuery({ ...browseQuery(browsePath.directoryPath, cwd), enabled: listingEnabled });
  const isBrowsePending = listingEnabled && listing.isPending;
  const browseResult = listingEnabled && listing.data && !listing.data.missing ? listing.data : null;
  const readFailed = listingEnabled && listing.isError;
  const accessError = readFailed ? ipc.errorText(listing.error, "This folder could not be read.") : null;
  const sorted = useMemo(() => sortBrowseEntries(browseResult?.entries ?? []), [browseResult]);
  const caseSensitive = !isWindowsPlatform(platform);
  const pinnedName = flow.kind === "confirm" ? flow.directoryName : "";
  const { visibleEntries, exactEntry } = useMemo(
    () =>
      pinnedName
        ? filterPinnedBrowseEntries({
            browseEntries: sorted,
            filterQuery: browsePath.filterQuery,
            pinnedDirectoryName: pinnedName,
            caseSensitive,
          })
        : filterFilesystemBrowseEntries(sorted, browsePath.filterQuery),
    [sorted, browsePath.filterQuery, pinnedName, caseSensitive],
  );

  const rows: Row[] = useMemo(() => {
    if (flow.kind === "sources") {
      const readiness = github.data ?? (github.isError ? null : { ready: false, hint: null });
      return filterSourceItems(sourceItems(readiness, hosts.data), query).map((item) => ({
        key: `source:${item.id}`,
        kind: "source" as const,
        item,
        disabled: item.disabled,
      }));
    }
    if (flow.kind === "new") {
      return [{ key: "new-project:existing", kind: "existing" as const, disabled: false as const }];
    }
    if (flow.kind === "repository" || !isBrowsing || relativeNeedsProject) return [];
    // T3 Code keeps ".." while a name is typed: its search terms hold the whole query, so filtering never drops it.
    const up: Row[] = browsePath.canBrowseUp ? [{ key: "browse:up", kind: "up", disabled: false }] : [];
    return [
      ...up,
      ...visibleEntries.map((entry) => ({
        key: `browse:${entry.full_path}`,
        kind: "folder" as const,
        entry,
        disabled: false as const,
      })),
    ];
  }, [
    flow.kind,
    hosts.data,
    github.data,
    github.isError,
    query,
    isBrowsing,
    browsePath.canBrowseUp,
    relativeNeedsProject,
    visibleEntries,
  ]);

  const found = highlightKey === null ? -1 : rows.findIndex((row) => row.key === highlightKey && !row.disabled);
  const highlightIndex = found < 0 ? null : found;
  const highlightedRow = highlightIndex === null ? null : rows[highlightIndex];
  const autoHighlight = flow.kind === "sources";
  const firstEnabled = autoHighlight ? moveHighlight(rows, null, 1) : null;
  const hasHighlightedBrowseItem =
    highlightedRow !== null && (highlightedRow.kind === "up" || highlightedRow.kind === "folder");
  const hasHighlightedNewProjectItem = flow.kind === "new" && highlightedRow !== null;

  const groupLabel =
    flow.kind === "sources"
      ? "Sources"
      : flow.kind === "confirm"
        ? "Select where to clone"
        : flow.kind === "new"
          ? ""
          : "Directories";
  const scrollMargin = LIST_PADDING + (groupLabel ? GROUP_LABEL_HEIGHT : 0);
  const list = useVirtualizer({
    count: rows.length,
    getScrollElement: () => listRef.current,
    estimateSize: (index) => (rows[index]?.disabled ? TALL_ROW_HEIGHT : ROW_HEIGHT),
    getItemKey: (index) => rows[index]?.key ?? index,
    overscan: 8,
    scrollMargin,
    paddingEnd: LIST_PADDING,
    scrollPaddingStart: LIST_PADDING,
    scrollPaddingEnd: LIST_PADDING,
    initialRect: { width: 576, height: 336 },
  });

  const addFolder = useMutation({
    mutationFn: (input: { path: string; create: boolean }) => ipc.addFolder(input.path, cwd, input.create),
  });
  const createProject = useMutation({
    mutationFn: (name: string) => ipc.createNewProject(name, newProjectFolderName(name)),
  });
  const startClone = useMutation({
    mutationFn: (input: { remoteUrl: string; destination: string; repository: string | null }) =>
      ipc.startClone(input.remoteUrl, input.destination, cwd, input.repository),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: CLONES_KEY }),
  });
  const pick = useMutation({ mutationFn: (initialPath: string | null) => ipc.pickFolder(initialPath) });
  const cloning = startClone.isPending;
  const pending = opening || addFolder.isPending || createProject.isPending || lookingUp || cloning || pick.isPending;

  const canSubmitBrowsePath = isBrowsing && !relativeNeedsProject;
  const willCreatePath =
    canSubmitBrowsePath &&
    !isBrowsePending &&
    accessError === null &&
    trimmed.length > 0 &&
    !hasHighlightedBrowseItem &&
    (hasTrailingPathSeparator(query) ? browseResult === null : exactEntry === null);
  // A path that names a listed folder submits that folder as it is spelled on disk.
  const resolvedPath = hasTrailingPathSeparator(query)
    ? (browseResult?.parent_path ?? trimmed)
    : (exactEntry?.full_path ?? trimmed);

  function focusInput() {
    requestAnimationFrame(() => inputRef.current?.focus());
  }

  function clearHighlight() {
    highlightCleared.current = true;
    setHighlightKey(null);
  }

  function moveTo(index: number | null) {
    highlightCleared.current = false;
    setHighlightKey(index === null ? null : (rows[index]?.key ?? null));
    if (index !== null) list.scrollToIndex(index, { align: "auto" });
  }

  function cancelNavigation() {
    navigation.current += 1;
    setPendingKey(null);
  }

  function cancelLookup() {
    lookupGeneration.current += 1;
    setLookingUp(false);
  }

  /** Loads the folder `nextQuery` lists while `rowKey` shows a spinner, then moves there, so the list never blinks. */
  async function navigate(rowKey: string | null, nextQuery: string, commit: () => void) {
    const generation = ++navigation.current;
    setPendingKey(rowKey);
    const next = getFilesystemBrowsePath(nextQuery, platform, true);
    if (next.isBrowsing && next.directoryPath && !(isExplicitRelativePath(nextQuery.trim()) && !cwd)) {
      await queryClient.prefetchQuery(browseQuery(next.directoryPath, cwd));
    }
    if (generation !== navigation.current) return;
    setPendingKey(null);
    commit();
  }

  /** Opens a flow from the sources list; going back returns to the list with its query. */
  function push(next: Flow, nextQuery: string) {
    cancelNavigation();
    cancelLookup();
    setParentQuery(query);
    setPublishTo(null);
    setFlow(next);
    setQuery(nextQuery);
    clearHighlight();
    focusInput();
  }

  /** Back to the sources list from any flow; from the list, out of Add project. */
  function goBack() {
    cancelNavigation();
    cancelLookup();
    if (flow.kind === "sources") {
      back();
      return;
    }
    setFlow({ kind: "sources" });
    setQuery(parentQuery);
    clearHighlight();
    focusInput();
  }

  /** Opens the project `added` registered. A clone or a new project closes the palette even when opening fails. */
  async function finish(path: string, addedInfo: AddedInfo) {
    setOpening(true);
    try {
      await added(path, addedInfo);
      close();
    } catch (error) {
      const title = addedInfo.source === "folder" ? "Failed to add project" : "Failed to open project";
      notify({ type: "error", title, description: ipc.errorText(error, t("An error occurred.")) });
      if (addedInfo.source !== "folder") close();
    } finally {
      setOpening(false);
    }
  }

  function guard(run: () => Promise<void>) {
    if (submitting.current) return;
    submitting.current = true;
    void run().finally(() => {
      submitting.current = false;
    });
  }

  function addPath(raw: string, picked: boolean) {
    const text = raw.trim();
    if (text.length === 0) return;
    const failed = (description: string) => notify({ type: "error", title: "Failed to add project", description });
    if (picked && isUnrepresentablePickedProjectPath(raw, platform)) return failed(PICKED_WHITESPACE);
    if (isUnsupportedWindowsProjectPath(text, platform)) {
      return failed("Windows-style paths are only supported on Windows.");
    }
    if (isExplicitRelativePath(text) && !cwd) return failed("Relative paths require an active project.");
    const path = resolveProjectPathForDispatch(text, cwd, platform);
    if (path.length === 0) return;
    guard(async () => {
      let folder: ipc.AddedFolder;
      try {
        folder = await addFolder.mutateAsync({ path, create: !picked });
      } catch (error) {
        failed(ipc.errorText(error, t("An error occurred.")));
        return;
      }
      await finish(folder.path, { source: "folder", cloning: false });
    });
  }

  function createNew() {
    const name = trimmed;
    if (flow.kind !== "new" || name.length === 0 || createProject.isPending) return;
    guard(async () => {
      let project: ipc.NewProject;
      try {
        project = await createProject.mutateAsync(name);
      } catch (error) {
        notify({
          type: "error",
          title: "Could not create the project",
          description: ipc.errorText(error, t("An error occurred.")),
        });
        return;
      }
      notify(
        project.commit_error === null
          ? { type: "success", title: `Created ${project.name}`, description: project.path }
          : {
              type: "warning",
              title: `Created ${project.name} without a first commit`,
              description: `${project.commit_error} The project is in ${project.path}.`,
            },
      );
      if (!project.commit_error && publishTo && destinations.some(([id]) => id === publishTo)) {
        setCreatedPath(project.path);
        await publishing.run(
          (token) =>
            forgeGit(
              { project: project.path },
              { type: "publish", provider: publishTo, private: true, name: newProjectFolderName(name) },
              token,
            ),
          async (outcome) => {
            notify({ type: "success", title: outcome.message, description: outcome.url });
            await finish(project.path, { source: "new", cloning: false });
          },
        );
        return;
      }
      await finish(project.path, { source: "new", cloning: false });
    });
  }

  async function continueToDestination(source: RemoteSource) {
    const raw = trimmed;
    if (raw.length === 0 || lookingUp) return;
    const incomplete = githubIncompleteOwnerRepositoryMessage(source, raw);
    if (incomplete) {
      notify({ type: "error", title: "Repository name incomplete", description: incomplete });
      return;
    }
    const initial = getAddProjectInitialQuery(info.data?.add_project_base_directory);
    if (source !== "github") {
      const remoteUrl = source === "url" ? normalizePastedCloneUrl(raw) : hostCloneUrl(source, raw);
      if (!remoteUrl) {
        notify({
          type: "error",
          title: "Repository name incomplete",
          description:
            source === "azure-devops"
              ? "Enter organization/project/repository."
              : "Enter the full owner/repository name.",
        });
        return;
      }
      const relative = getCloneDirectoryPath(remoteUrl, info.data?.ghq_clone_layout === true);
      const directoryName = relative.split("/").at(-1)!;
      setFlow({ kind: "confirm", source, remoteUrl, repository: null, title: raw, address: remoteUrl, directoryName });
      setQuery(getCloneDestinationPath(initial, relative));
      clearHighlight();
      focusInput();
      return;
    }
    const generation = ++lookupGeneration.current;
    setLookingUp(true);
    try {
      const repository = await ipc.githubLookup(raw);
      if (generation !== lookupGeneration.current) return;
      const relative = getCloneDirectoryPath(
        repository.url,
        info.data?.ghq_clone_layout === true,
        repository.name_with_owner,
      );
      const directoryName = relative.split("/").at(-1)!;
      setFlow({
        kind: "confirm",
        source,
        remoteUrl: repository.url,
        repository: repository.name_with_owner,
        title: repository.name_with_owner,
        address: repository.url,
        directoryName,
      });
      setQuery(getCloneDestinationPath(initial, relative));
      clearHighlight();
      focusInput();
    } catch (error) {
      if (generation !== lookupGeneration.current) return;
      notify({
        type: "error",
        title: "Repository lookup failed",
        description: ipc.errorText(error, t("An error occurred.")),
      });
    } finally {
      if (generation === lookupGeneration.current) setLookingUp(false);
    }
  }

  function cloneTo(rawDestination: string) {
    if (flow.kind !== "confirm") return;
    const text = rawDestination.trim();
    if (text.length === 0 || cloning) return;
    const failed = (description: string) => notify({ type: "error", title: "Clone failed", description });
    if (isUnsupportedWindowsProjectPath(text, platform)) {
      return failed("Windows-style paths are only supported on Windows.");
    }
    if (isExplicitRelativePath(text) && !cwd) return failed("Relative paths require an active project.");
    const destination = resolveProjectPathForDispatch(text, cwd, platform);
    if (destination.length === 0) return;
    const { remoteUrl, repository } = flow;
    guard(async () => {
      let snapshot: Awaited<ReturnType<typeof ipc.startClone>>;
      try {
        snapshot = await startClone.mutateAsync({ remoteUrl, destination, repository });
      } catch (error) {
        failed(ipc.errorText(error, t("An error occurred.")));
        return;
      }
      await finish(snapshot.path, { source: "clone", cloning: true });
    });
  }

  /** The submit button and Enter on the typed text: the flow's own action. */
  function submit() {
    switch (flow.kind) {
      case "sources":
        return;
      case "new":
        return createNew();
      case "repository":
        return void continueToDestination(flow.source);
      case "folder":
        if (canSubmitBrowsePath) addPath(resolvedPath, false);
        return;
      case "confirm":
        if (canSubmitBrowsePath) cloneTo(resolvedPath);
        return;
    }
  }

  function browseTo(name: string) {
    const nextQuery = pinnedName
      ? getCloneDestinationBrowsePath({
          browseDirectoryPath: browsePath.directoryPath,
          selectedDirectoryName: name,
          cloneDirectoryName: pinnedName,
          caseSensitive,
        })
      : appendBrowsePathSegment(browsePath.directoryPath, name);
    const entry = visibleEntries.find((candidate) => candidate.name === name);
    void navigate(entry ? `browse:${entry.full_path}` : null, nextQuery, () => {
      clearHighlight();
      setQuery(nextQuery);
      focusInput();
    });
  }

  function browseUp() {
    const parentPath = browsePath.parentPath;
    if (parentPath === null) return;
    const nextQuery = getCloneDestinationPath(parentPath, pinnedName);
    void navigate("browse:up", parentPath, () => {
      clearHighlight();
      setQuery(nextQuery);
      focusInput();
    });
  }

  function activate(row: Row) {
    if (row.disabled) return;
    switch (row.kind) {
      case "source": {
        const id = row.item.id;
        if (id === "new") return push({ kind: "new" }, "");
        if (id === "folder") {
          const initial = getAddProjectInitialQuery(info.data?.add_project_base_directory);
          return void navigate(row.key, initial, () => push({ kind: "folder" }, initial));
        }
        return push({ kind: "repository", source: id }, "");
      }
      case "existing":
        return goBack();
      case "up":
        return browseUp();
      case "folder":
        return browseTo(row.entry.name);
    }
  }

  async function openFileManager(initial?: string) {
    if (pick.isPending || !isBrowsing) return;
    const start = trimmed
      ? hasTrailingPathSeparator(query)
        ? (browseResult?.parent_path ?? trimmed)
        : browsePath.directoryPath || trimmed
      : null;
    let picked: string | null;
    try {
      picked = await pick.mutateAsync(
        initial ?? (start && !relativeNeedsProject ? resolveProjectPathForDispatch(start, cwd, platform) : null),
      );
    } catch (error) {
      notify({
        type: "error",
        title: "Failed to add project",
        description: ipc.errorText(error, "The folder picker could not open."),
      });
      return;
    }
    if (!picked) {
      focusInput();
      return;
    }
    if (flow.kind === "confirm") {
      const destination = getCloneDestinationForPickedFolder({
        pickedPath: picked,
        cloneDirectoryName: flow.directoryName,
        caseSensitive,
      });
      cloneTo(destination);
      return;
    }
    addPath(picked, true);
  }

  /** Tab while browsing: into the highlighted folder, or the typed name completed as far as the folders agree. */
  function tabComplete(): boolean {
    if (highlightedRow?.kind === "up") {
      browseUp();
      return true;
    }
    const completion =
      highlightedRow?.kind === "folder"
        ? { name: highlightedRow.entry.name, isComplete: true }
        : getFilesystemBrowseTabCompletion(visibleEntries, browsePath.filterQuery);
    if (completion?.isComplete) {
      browseTo(completion.name);
      return true;
    }
    if (completion && !pinnedName) {
      clearHighlight();
      setQuery(`${browsePath.directoryPath}${completion.name}`);
      return true;
    }
    // Nothing to complete yet: keep Tab, so a fast typist is not thrown out of the field while folders load.
    return isBrowsePending;
  }

  /** Enter with the platform's modifier: the flow's action even while a row is highlighted. */
  function submitWithModifier() {
    if (flow.kind === "new" || flow.kind === "repository" || canSubmitBrowsePath) submit();
  }

  useHotkey("Mod+Enter", submitWithModifier, {
    target: inputRef,
    ignoreInputs: false,
    preventDefault: true,
    stopPropagation: true,
    conflictBehavior: "allow",
  });

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    const composing = event.nativeEvent.isComposing || event.keyCode === 229;
    const modifier = mac ? event.metaKey : event.ctrlKey;
    if (event.key === "Enter") {
      // Enter that confirms an IME composition is part of typing.
      if (composing) return;
      if (modifier) {
        // The hotkey above takes it first; this is the fallback while it has not reached the field yet.
        if (!event.defaultPrevented) submitWithModifier();
        event.preventDefault();
        event.stopPropagation();
        return;
      }
      if (
        flow.kind === "repository" ||
        (flow.kind === "new" && !hasHighlightedNewProjectItem) ||
        (canSubmitBrowsePath && !hasHighlightedBrowseItem)
      ) {
        event.preventDefault();
        submit();
        return;
      }
      const row = highlightedRow ?? (firstEnabled === null ? null : rows[firstEnabled]);
      if (row) {
        event.preventDefault();
        activate(row);
      }
      return;
    }
    if (event.shiftKey && (event.key === "Home" || event.key === "End")) return;
    if (event.ctrlKey || event.shiftKey || event.altKey || event.metaKey) return;
    switch (event.key) {
      case "ArrowDown":
      case "ArrowUp": {
        if (composing) return;
        event.preventDefault();
        if (event.key === "ArrowDown" && highlightCleared.current && firstEnabled !== null) return moveTo(firstEnabled);
        return moveTo(moveHighlight(rows, highlightIndex, event.key === "ArrowDown" ? 1 : -1));
      }
      case "Tab": {
        if (!isBrowsing || relativeNeedsProject || composing) return;
        if (tabComplete()) event.preventDefault();
        return;
      }
      case "Backspace": {
        if (query === "" && !event.repeat && !composing) {
          event.preventDefault();
          goBack();
        }
        return;
      }
    }
  }

  function onChange(next: string) {
    cancelNavigation();
    clearHighlight();
    if (flow.kind === "repository" && next !== query) cancelLookup();
    setQuery(pathFlow ? resolvePastedPath(query, next) : next);
    // Emptying the folder browser leaves it, as T3 Code pops a page that opened with a path.
    if (next === "" && flow.kind === "folder") goBack();
  }

  const shortcut = (highlighted: boolean) => (highlighted ? `${mac ? "⌘" : "Ctrl"} Enter` : "Enter");
  const accessory = submitButtonFor({
    flow,
    creating: createProject.isPending,
    working: lookingUp || cloning,
    cloning,
    isBrowsing,
    willCreatePath,
    canSubmit: trimmed.length > 0 && !pending,
    relativeNeedsProject,
    shortcut: shortcut(flow.kind === "new" ? hasHighlightedNewProjectItem : hasHighlightedBrowseItem),
  });
  const placeholder =
    flow.kind === "sources"
      ? "Search..."
      : flow.kind === "new"
        ? t("Project name")
        : flow.kind === "repository"
          ? flow.source === "url"
            ? "Enter Git clone URL"
            : flow.source === "azure-devops"
              ? "Enter Azure DevOps repository (organization/project/repo)"
              : `Enter ${PROVIDERS.find(([id]) => id === flow.source)?.[1]} repository (owner/repo)`
          : "Enter path (e.g. ~/projects/my-app)";
  const emptyMessage =
    flow.kind === "repository"
      ? flow.source === "url"
        ? "Enter a Git clone URL and press Enter to continue."
        : flow.source === "github"
          ? "Enter a repository path and press Enter to look it up."
          : "Enter a repository path and press Enter to continue."
      : flow.kind === "confirm"
        ? "Choose a destination path and press Enter to clone."
        : relativeNeedsProject
          ? "Relative paths require an active project."
          : willCreatePath
            ? "Press Enter to create this folder and add it as a project."
            : t("No matching commands, projects, or threads.");
  const inputPadding = inputEndPadding({
    flow,
    hasHighlightedNewProjectItem,
    isBrowsing,
    willCreatePath,
    hasHighlightedBrowseItem,
  });
  if (createdPath) {
    const keepLocal = () => {
      if (publishing.busy || opening) return;
      publishing.cancel();
      guard(() => finish(createdPath, { source: "new", cloning: false }));
    };
    return (
      <Dialog
        open
        onOpenChange={(open) => {
          if (!open) keepLocal();
        }}
      >
        <DialogPopup>
          <DialogTitle>Project created locally</DialogTitle>
          <p className="my-3 text-sm break-all">{createdPath}</p>
          <ConfirmBar state={{ ...publishing, cancel: keepLocal }} />
          {!publishing.ask && !publishing.busy && <Button onClick={keepLocal}>Open local project</Button>}
        </DialogPopup>
      </Dialog>
    );
  }
  const listId = `${baseId}-list`;
  const optionId = (row: Row) => `${baseId}-${row.key}`;

  return (
    <Dialog
      open
      persistentElements={[".add-project-toasts"]}
      onOpenChange={(open, details) => {
        if (open) return;
        if (details.reason === "escape-key") {
          // Held Escape repeats; only a fresh press steps back.
          if (!details.event?.repeat) goBack();
          return;
        }
        if (details.reason === "back") return goBack();
        close();
      }}
    >
      <DialogPopup className="add-project" initialFocus={() => inputRef.current}>
        <DialogTitle className="sr-only">{t("Add project")}</DialogTitle>
        <div className="ap-input-row">
          <span className="ap-input-start">
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              className="ap-back"
              aria-label={t("Back")}
              onClick={goBack}
            >
              <Icon name="arrow-left" />
            </Button>
          </span>
          <input
            ref={inputRef}
            className={cn("ap-input", inputPadding)}
            value={query}
            placeholder={placeholder}
            aria-label={placeholder}
            aria-describedby={accessory ? `${baseId}-submit` : undefined}
            aria-activedescendant={highlightedRow ? optionId(highlightedRow) : undefined}
            aria-controls={rows.length > 0 ? listId : undefined}
            role="combobox"
            aria-expanded={rows.length > 0}
            aria-autocomplete="list"
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            onChange={(event) => onChange(event.target.value)}
            onKeyDown={onKeyDown}
          />
          {accessory ? <SubmitButton id={`${baseId}-submit`} {...accessory} onSubmit={submit} /> : null}
        </div>
        <div className="ap-panel">
          {flow.kind === "new" && info.data ? (
            <NewProjectSummary
              name={trimmed}
              pathPreview={getNewProjectPathPreview(info.data.projects_root, trimmed)}
              projectsRoot={info.data.projects_root}
            />
          ) : null}
          {flow.kind === "new" && destinations.length > 0 && (
            <div className="mx-4 my-2 flex items-center justify-between gap-2 text-sm">
              {t("Publish repository")}
              <ChoiceSelect
                label={t("Publish repository")}
                value={publishTo ?? ""}
                options={[
                  { value: "", label: "Local only" },
                  ...destinations.map(([id, label]) => ({ value: id, label: `${label} · Private` })),
                ]}
                onChange={(id) => setPublishTo(id || null)}
              />
            </div>
          )}
          {flow.kind === "confirm" ? (
            <RemoteRepositorySummary source={flow.source} title={flow.title} description={flow.address} />
          ) : null}
          {accessError ? (
            <div role="alert" className="ap-message">
              {accessError}
            </div>
          ) : isBrowsePending && browseResult === null ? (
            <div role="status" className="ap-message">
              Loading folders...
            </div>
          ) : null}
          {rows.length > 0 ? (
            <div ref={listRef} className="ap-list" id={listId} role="listbox" aria-label={groupLabel || "New project"}>
              <RowLight />
              {groupLabel ? (
                <div className="ap-group-label" aria-hidden>
                  {groupLabel}
                </div>
              ) : null}
              <div className="ap-rows" style={{ height: list.getTotalSize() - LIST_PADDING }}>
                {list.getVirtualItems().map((virtual) => {
                  const row = rows[virtual.index];
                  if (!row) return null;
                  return (
                    <div
                      key={virtual.key}
                      className="ap-row-slot"
                      // `top`, not a transform: the sliding highlight reads the row's offsetTop.
                      style={{ top: virtual.start - scrollMargin }}
                      data-index={virtual.index}
                      ref={list.measureElement}
                    >
                      <PaletteRow
                        id={optionId(row)}
                        row={row}
                        highlighted={virtual.index === highlightIndex}
                        pending={pendingKey === row.key}
                        loadingGithub={row.kind === "source" && row.item.id === "github" && github.isPending}
                        onHover={() => {
                          if (row.disabled || virtual.index === highlightIndex) return;
                          highlightCleared.current = false;
                          setHighlightKey(row.key);
                        }}
                        onActivate={() => activate(row)}
                        onSetup={openSourceControlSettings}
                      />
                    </div>
                  );
                })}
              </div>
            </div>
          ) : isBrowsePending || accessError ? null : (
            <div className="ap-empty">{emptyMessage}</div>
          )}
        </div>
        <PaletteFooter
          actionLabel={footerActionLabel({
            flow,
            highlighted: highlightedRow !== null,
            canSubmitBrowsePath,
            hasHighlightedBrowseItem,
          })}
          trailing={
            isBrowsing ? (
              <>
                {flow.kind === "folder" && wslRoot && (
                  <Button
                    variant="ghost"
                    size="xs"
                    className="ap-footer-action"
                    disabled={pick.isPending}
                    onClick={() => void openFileManager(wslRoot)}
                  >
                    Open WSL folder
                  </Button>
                )}
                <Button
                  variant="ghost"
                  size="xs"
                  className="ap-footer-action"
                  disabled={pick.isPending}
                  onClick={() => void openFileManager()}
                >
                  {`Open in ${fileManagerName(platform || navigatorPlatform)}`}
                </Button>
              </>
            ) : null
          }
        />
      </DialogPopup>
    </Dialog>
  );
}

type SubmitSpec = { label: string; tooltip: string; shortcut: string; disabled: boolean };

/** The button at the input's end, as T3 Code labels it in each flow; none on the sources list or a typed non-path. */
export function submitButtonFor(input: {
  flow: Flow;
  creating: boolean;
  /** A GitHub lookup or a clone's start is running. */
  working: boolean;
  cloning: boolean;
  isBrowsing: boolean;
  willCreatePath: boolean;
  /** Something is typed and nothing else runs. */
  canSubmit: boolean;
  relativeNeedsProject: boolean;
  shortcut: string;
}): SubmitSpec | null {
  const { flow } = input;
  if (flow.kind === "new") {
    return {
      label: input.creating ? "Creating" : "Create",
      tooltip: `Create (${input.shortcut})`,
      shortcut: input.shortcut,
      disabled: !input.canSubmit,
    };
  }
  if (flow.kind === "repository") {
    const action = flow.source === "github" ? "Lookup" : "Continue";
    return {
      label: input.working ? "Working" : action,
      tooltip: `${action} (Enter)`,
      shortcut: "Enter",
      disabled: !input.canSubmit,
    };
  }
  if (flow.kind === "sources" || !input.isBrowsing) return null;
  const confirm = flow.kind === "confirm";
  const action = confirm
    ? input.willCreatePath
      ? "Create & Clone"
      : "Clone"
    : input.willCreatePath
      ? "Create & Add"
      : "Add";
  return {
    label: confirm && input.cloning ? "Cloning" : action,
    tooltip: `${action} (${input.shortcut})`,
    shortcut: input.shortcut,
    disabled: input.relativeNeedsProject || (confirm && input.cloning),
  };
}

/** Room at the input's end for its submit button, as wide as the button's longest label. */
export function inputEndPadding(input: {
  flow: Flow;
  hasHighlightedNewProjectItem: boolean;
  isBrowsing: boolean;
  willCreatePath: boolean;
  hasHighlightedBrowseItem: boolean;
}): string | undefined {
  if (input.hasHighlightedNewProjectItem) return "ap-pad-38";
  if (input.flow.kind === "repository" || input.flow.kind === "new") return "ap-pad-32";
  if (!input.isBrowsing || input.flow.kind === "sources") return undefined;
  if (input.willCreatePath) return "ap-pad-38";
  return input.hasHighlightedBrowseItem ? "ap-pad-30" : "ap-pad-24";
}

/** What Enter does, for the footer: none when it adds the typed path, as the submit button says that. */
export function footerActionLabel(input: {
  flow: Flow;
  highlighted: boolean;
  canSubmitBrowsePath: boolean;
  hasHighlightedBrowseItem: boolean;
}): string | undefined {
  const { flow } = input;
  if (flow.kind === "new") return input.highlighted ? "Select" : "Create";
  if (flow.kind === "repository") return flow.source === "github" ? "Lookup" : "Continue";
  return !input.canSubmitBrowsePath || input.hasHighlightedBrowseItem ? "Select" : undefined;
}

// A fragment, as the kit draws a plain "Enter" as its symbol.
const Cap = ({ children }: { children: string }) => (
  <Kbd className="ap-kbd">
    <>{children}</>
  </Kbd>
);

export function SubmitButton({
  id,
  label,
  tooltip,
  shortcut,
  disabled,
  onSubmit,
}: SubmitSpec & { id: string; onSubmit: () => void }) {
  return (
    <TooltipRoot>
      <TooltipTrigger>
        <Button
          id={id}
          type="button"
          variant="secondary"
          size="sm"
          className="ap-submit"
          aria-label={tooltip}
          disabled={disabled}
          onMouseDown={(event) => event.preventDefault()}
          onClick={onSubmit}
        >
          <span>{label}</span>
          <Cap>{shortcut}</Cap>
        </Button>
      </TooltipTrigger>
      <TooltipContent side="top">{tooltip}</TooltipContent>
    </TooltipRoot>
  );
}

export function PaletteRow({
  id,
  row,
  highlighted,
  pending = false,
  loadingGithub = false,
  onHover,
  onActivate,
  onSetup,
}: {
  id: string;
  row: Row;
  highlighted: boolean;
  pending?: boolean;
  loadingGithub?: boolean;
  onHover: () => void;
  onActivate: () => void;
  onSetup?: () => void;
}) {
  const common = {
    id,
    role: "option" as const,
    "aria-selected": highlighted,
    "aria-disabled": row.disabled || undefined,
    "aria-busy": pending || undefined,
    "data-highlighted": highlighted || undefined,
    "data-disabled": row.disabled || undefined,
    onMouseMove: onHover,
    // The field keeps focus, and with it the keyboard.
    onMouseDown: (event: { preventDefault: () => void }) => event.preventDefault(),
    onClick: onActivate,
  };
  const spinner = pending ? <Icon name="loader-circle" className="ap-row-icon ap-spin" /> : null;
  if (row.kind === "up" || row.kind === "folder") {
    return (
      <div {...common} className="ap-row">
        <Icon name={row.kind === "up" ? "arrow-up" : "folder"} className="ap-row-icon" />
        <span className="ap-row-text">
          <span className="ap-row-title">{row.kind === "up" ? ".." : row.entry.name}</span>
        </span>
        {spinner}
      </div>
    );
  }
  if (row.kind === "existing") {
    return (
      <div {...common} className="ap-row">
        <Icon name="folder-plus" className="ap-row-icon" />
        <span className="ap-row-text">
          <span className="ap-row-title">Add existing project</span>
          <span className="ap-row-description">Open a folder or clone a repository</span>
        </span>
        <Icon name="chevron-right" className="ap-row-icon ap-row-chevron" />
      </div>
    );
  }
  const { item } = row;
  const needsSetup = item.disabled && !loadingGithub;
  return (
    <div {...common} className={cn("ap-row", row.disabled && "ap-row-tall")}>
      <Icon name={SOURCE_ICONS[item.id] ?? "globe"} className="ap-row-icon" />
      <span className="ap-row-text">
        <span className="ap-row-title">{item.title}</span>
        <span className="ap-row-description">{item.description}</span>
      </span>
      {needsSetup ? <SetupRequired hint={item.hint} onSetup={onSetup} /> : null}
      {spinner}
    </div>
  );
}

function SetupRequired({ hint, onSetup }: { hint: string | null; onSetup?: () => void }) {
  const text = hint ?? SETUP_FALLBACK_HINT;
  return (
    <span className="ap-setup-slot">
      <TooltipRoot>
        <TooltipTrigger>
          <button
            type="button"
            className="ap-setup press"
            aria-label={`Setup Required: ${text}`}
            onMouseDown={(event) => {
              event.preventDefault();
              event.stopPropagation();
            }}
            onClick={(event) => {
              event.stopPropagation();
              onSetup?.();
            }}
          >
            Setup Required
          </button>
        </TooltipTrigger>
        <TooltipContent side="left">{text}</TooltipContent>
      </TooltipRoot>
    </span>
  );
}

export function NewProjectSummary({
  name,
  pathPreview,
  projectsRoot,
}: {
  name: string;
  pathPreview: string;
  projectsRoot: string;
}) {
  return (
    <div className="ap-summary">
      <div className="ap-row ap-summary-row">
        <Icon name={SOURCE_ICONS.new ?? "git-branch"} className="ap-row-icon" />
        <span className="ap-row-text">
          <span className="ap-row-title">{name.length > 0 ? name : "New project"}</span>
          <span className="ap-row-description">
            {name.length > 0 ? `Creates ${pathPreview}` : `Goes in ${projectsRoot}`}
          </span>
        </span>
      </div>
    </div>
  );
}

export function RemoteRepositorySummary({
  source,
  title,
  description,
}: {
  source: RemoteSource;
  title: string;
  description: string;
}) {
  return (
    <div className="ap-summary">
      <div className="ap-group-label">Repository</div>
      <div className="ap-row ap-summary-row">
        <Icon name={SOURCE_ICONS[source] ?? "globe"} className="ap-row-icon" />
        <span className="ap-row-text">
          <span className="ap-row-title">{title}</span>
          <span className="ap-row-description">{description}</span>
        </span>
      </div>
    </div>
  );
}

/** The hint footer of a palette page: every page of Add project steps back on Backspace and Escape. */
export function PaletteFooter({ actionLabel, trailing }: { actionLabel: string | undefined; trailing?: ReactNode }) {
  const t = useTranslation();
  return (
    <div className="ap-footer">
      <div className="ap-hints">
        <span className="ap-hint">
          <span className="ap-kbd-group">
            <Kbd className="ap-kbd" aria-label="Arrow Up">
              <Icon name="arrow-up" className="ap-kbd-icon" />
            </Kbd>
            <Kbd className="ap-kbd" aria-label="Arrow Down">
              <Icon name="arrow-down" className="ap-kbd-icon" />
            </Kbd>
          </span>
          Navigate
        </span>
        {actionLabel ? (
          <span className="ap-hint">
            <Cap>Enter</Cap>
            {actionLabel}
          </span>
        ) : null}
        <span className="ap-hint">
          <Cap>Backspace</Cap>
          {t("Back")}
        </span>
        <span className="ap-hint">
          <Cap>Esc</Cap>
          {t("Back")}
        </span>
      </div>
      {trailing}
    </div>
  );
}
