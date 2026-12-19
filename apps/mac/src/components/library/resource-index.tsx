import { productAction } from "../platform/desktop-usage.js";
import {
  ChevronRightIcon,
  FolderIcon,
  GitForkIcon,
  LockIcon,
  RefreshCwIcon,
} from "lucide-react";
import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import type { ProjectResource as Resource } from "../../types.js";
import { Button } from "../ui/button.js";
import { Icon } from "../ui/icon.js";
import { EmptyState } from "../ui/empty-state.js";
import {
  HeadingRefresh,
  PageHeading,
  type HeadingWarning,
} from "../ui/page-heading.js";
import { AccessPill, IndexAccessDialog } from "./index-access.js";
import type { RequestAccessProps } from "../access/request-access.js";
import { useToasts } from "../ui/toasts.js";
import {
  applyPageFilters,
  clearFilterPicks,
  collectionNoun,
  creditedMember,
  defaultIndexFilters,
  effectiveFilters,
  filterPicksActive,
  indexPages,
  isFork,
  sortDirection,
  type IndexFilterKey,
  type IndexFilters,
  type IndexRepository,
} from "./index-pages.js";
import { LoadingRegion } from "../ui/loading-region.js";
import {
  CollectionSkeleton,
  IndexTableSkeleton,
} from "./collection-skeleton.js";
import {
  skillSummaryKey,
  type SkillSummaries,
} from "../skills/use-skill-summaries.js";
import { SkillPeek, IndexTable } from "./index-table.js";
import { groupSkillCopies, type ResourceRow } from "./resource-catalog.js";
import { ListPeek } from "./list-peek.js";
import { sessionTree } from "../sessions/session-tree.js";
import { IndexToolbar, useFilterCategories } from "./index-toolbar.js";
import type { IndexStatus } from "../skills/skill-status.js";
import { useMemberLabel } from "../access/member-names.js";
import { useRowIntent } from "./resource-menu.js";

export interface ResourceIndexProps {
  skillSummaries: SkillSummaries;
  kind: Resource["kind"];
  resources: Resource[];
  filters: IndexFilters;
  onFilters: (filters: IndexFilters) => void;
  user: string | null;
  displayTitle: (resource: Resource) => string;
  statusOf?: (resource: Resource) => IndexStatus | null;
  repositories: IndexRepository[];
  multiMember?: boolean;
  connected: boolean;
  connect?: { repositories: boolean; busy: boolean; onConnect: () => void };
  noAccess?: boolean;
  loading?: boolean;
  discovering?: boolean;
  discoveryResult?: { errors: string[]; failed?: boolean };
  onRefreshLocal?: () => void;
  heading: string;
  warnings?: readonly HeadingWarning[];
  accessRequest?: React.ReactElement<RequestAccessProps>;
  floatingAction?: React.ReactNode;
  tabs?: React.ReactNode;
  focusResource?: string;
  onFocusHandled?: () => void;
  onOpen: (id: string) => void;
}

const noStatus = () => null;

export function ResourceIndex({
  skillSummaries,
  kind,
  resources,
  filters,
  onFilters: updateFilters,
  user,
  displayTitle,
  statusOf = noStatus,
  repositories,
  multiMember = false,
  connected,
  connect,
  noAccess,
  loading,
  discovering = false,
  discoveryResult,
  onRefreshLocal,
  heading,
  warnings,
  accessRequest,
  floatingAction,
  tabs,
  focusResource,
  onFocusHandled,
  onOpen: openResource,
}: ResourceIndexProps) {
  const memberName = useMemberLabel(user);
  const rowIntent = useRowIntent();
  const { notify } = useToasts();
  const discoveryErrors = discoveryResult?.errors ?? [];
  const discoveryFailed = !resources.length && discoveryErrors.length > 0;
  // A completed refresh can still report items it couldn't read; repeating it
  // won't fix them. Only a refresh that didn't complete is a failed refresh.
  const refreshFailed = Boolean(discoveryResult?.failed);
  const [refreshRequest, setRefreshRequest] = useState<{
    result: typeof discoveryResult;
    reported?: boolean;
  } | null>(null);
  const refreshing = discovering || refreshRequest !== null;
  const refreshLocal = (options?: { reported: boolean }) => {
    if (!onRefreshLocal || refreshing) return;
    setRefreshRequest({ result: discoveryResult, reported: options?.reported });
    onRefreshLocal();
  };
  useEffect(() => {
    if (
      !refreshRequest ||
      !discoveryResult ||
      discovering ||
      discoveryResult === refreshRequest.result
    )
      return;
    setRefreshRequest(null);
    if (!discoveryResult?.errors.length && !refreshRequest.reported)
      notify({
        kind: "success",
        title: `Local ${collectionNoun(kind)} refreshed`,
      });
  }, [discovering, discoveryResult, refreshRequest, kind, notify]);
  const page = indexPages[kind];
  const onFilters = (next: IndexFilters) => {
    if (next.sort !== filters.sort || next.direction !== filters.direction)
      productAction()("resource_sort_changed");
    else if (next.query === filters.query)
      productAction()("resource_filter_applied");
    updateFilters(next);
  };
  const onOpen = (id: string) => {
    if (filters.query.trim()) productAction()("resource_search_result_opened");
    openResource(id);
  };
  const lastSearch = useRef("");
  const root = useRef<HTMLElement>(null);
  const showRepository =
    kind === "skill"
      ? resources.some((skill) => skill.repositoryName)
      : repositories.length > 1;
  const categories = useFilterCategories(
    page,
    resources,
    filters,
    user,
    memberName,
    repositories,
  );
  const applied = useMemo(
    () => effectiveFilters(filters, categories),
    [filters, categories],
  );
  const stalePicks = Object.entries(filters.picks ?? {}).some(
    ([id, picks]) =>
      (picks?.length ?? 0) >
      (applied.picks?.[id as IndexFilterKey]?.length ?? 0),
  );
  useEffect(() => {
    if (stalePicks) updateFilters(applied);
  }, [stalePicks, applied, updateFilters]);
  const visible = useMemo<ResourceRow[]>(() => {
    const matches = applyPageFilters(page, resources, applied, {
      displayTitle,
      user,
      memberName,
      statusOf,
    });
    return page.kind === "skill" ? groupSkillCopies(matches) : matches;
  }, [page, resources, applied, displayTitle, user, memberName, statusOf]);
  useEffect(() => {
    const query = filters.query.trim();
    if (!query) {
      lastSearch.current = "";
      return;
    }
    const timer = window.setTimeout(() => {
      if (
        query === lastSearch.current ||
        document.hidden ||
        !document.hasFocus()
      )
        return;
      lastSearch.current = query;
      productAction()(
        "resource_search_completed",
        visible.length === 0
          ? "zero"
          : visible.length === 1
            ? "one"
            : "several",
      );
    }, 750);
    return () => window.clearTimeout(timer);
  }, [filters.query, visible.length]);
  const family = useMemo(() => {
    if (kind !== "session") return undefined;
    const tree = sessionTree(resources);
    const byId = new Map(resources.map((item) => [item.resourceId, item]));
    return (session: Resource) => {
      const parent = byId.get(tree.parents.get(session.resourceId) ?? "");
      return {
        parent: parent && displayTitle(parent),
        forks: tree.children.get(session.resourceId)?.length ?? 0,
      };
    };
  }, [kind, resources, displayTitle]);
  const duplicatePlanTitles = useMemo(() => {
    const seen = new Set<string>();
    const duplicates = new Set<string>();
    if (kind === "plan") {
      for (const resource of resources) {
        const title = displayTitle(resource).toLocaleLowerCase();
        if (seen.has(title)) duplicates.add(title);
        seen.add(title);
      }
    }
    return duplicates;
  }, [kind, resources, displayTitle]);
  const duplicatePlan = (resource: Resource) =>
    duplicatePlanTitles.size > 0 &&
    duplicatePlanTitles.has(displayTitle(resource).toLocaleLowerCase());
  const picked = filterPicksActive(applied);
  const searched = filters.query.trim();
  const filtered = Boolean(searched) || picked;
  const noun = collectionNoun(kind);
  const list = kind !== "skill";
  const showPerson =
    (list && multiMember) ||
    resources.some((resource) => creditedMember(page, resource, user) !== user);
  const toolbarShown = resources.length > 0 || filtered || discovering;
  const restrictedEmpty = Boolean(noAccess) && !resources.length;
  const emptyRefresh =
    list &&
    connected &&
    Boolean(onRefreshLocal) &&
    !toolbarShown &&
    !discoveryFailed &&
    !restrictedEmpty;
  const toolbarAction = kind === "skill" && toolbarShown;
  const inlineAction = Boolean(
    floatingAction &&
    !resources.length &&
    !filtered &&
    !discovering &&
    !discoveryErrors.length &&
    !noAccess &&
    connected,
  );
  const connectButton = ({
    compact = false,
    blocked = false,
  }: { compact?: boolean; blocked?: boolean } = {}) =>
    connect && (
      <Button
        size={compact ? "sm" : "md"}
        variant={compact ? "secondary" : "primary"}
        disabled={connect.busy || blocked}
        onClick={connect.onConnect}
      >
        <Icon icon={FolderIcon} />
        {connect.repositories ? "Connect repositories" : "Connect folder"}
      </Button>
    );
  const renderConnection = (request: React.ReactNode, sending: boolean) => (
    <IndexAccessDialog
      label={request || noAccess ? "Access limited" : "Not on this Mac"}
      busy={sending}
    >
      <section className="index-access-section">
        <FolderIcon size={16} aria-hidden="true" />
        <div className="index-access-section-body">
          <h3 className="index-access-title">Not on this Mac</h3>
          <p className="index-access-description">
            Connect{" "}
            {connect?.repositories ? "the repositories" : "the project folder"}{" "}
            {noAccess ? "to find local items." : `to ${connectPurposes[kind]}.`}
          </p>
          <div className="index-access-connect">
            {connectButton({ compact: true, blocked: sending })}
          </div>
        </div>
      </section>
      {(request || noAccess) && (
        <section className="index-access-section">
          <LockIcon size={16} aria-hidden="true" />
          <div className="index-access-section-body">
            <h3 className="index-access-title">
              {noAccess ? `Shared ${noun} are restricted` : "Editing access"}
            </h3>
            <p className="index-access-description">
              {noAccess
                ? `Your role cannot see ${noun} shared in this project.`
                : `You need editing access to update the team’s shared ${noun}.`}
            </p>
            {request}
          </div>
        </section>
      )}
    </IndexAccessDialog>
  );
  const access =
    !connected && connect ? (
      accessRequest ? (
        React.cloneElement(accessRequest, { renderInDialog: renderConnection })
      ) : (
        renderConnection(null, false)
      )
    ) : noAccess ? (
      <AccessPill
        label="Restricted"
        title={`Shared ${noun} are restricted`}
        icon={LockIcon}
      >
        <p className="index-access-description">
          Your role cannot see {noun} shared in this project.
        </p>
        {accessRequest}
      </AccessPill>
    ) : (
      accessRequest
    );
  const refreshButton = list &&
    onRefreshLocal &&
    (toolbarShown || emptyRefresh) && (
      <HeadingRefresh
        label="Refresh local items"
        busy={refreshing}
        onRefresh={refreshLocal}
      />
    );
  const headingStatus =
    list && toolbarShown
      ? access
      : !list || !restrictedEmpty
        ? accessRequest
        : undefined;
  const discoveryWarning: HeadingWarning = refreshFailed
    ? {
        id: "local-refresh",
        label: refreshing ? "Checking…" : "Refresh failed",
        title: `Couldn’t refresh local ${noun}`,
        description: `New or changed ${noun} on this Mac may be missing. The list shows what Thencee found last time.`,
        details: discoveryErrors,
        action: onRefreshLocal && {
          label: refreshing ? "Checking…" : "Try again",
          busy: refreshing,
          onAction: refreshLocal,
          retry: { fixed: `Local ${noun} refreshed.` },
        },
      }
    : {
        id: "local-unreadable",
        label: refreshing ? "Checking…" : "Files skipped",
        title: `Couldn’t read some local ${noun}`,
        description: `They aren’t in this list. Fix or remove these files, then refresh.`,
        details: discoveryErrors,
      };
  const headShown = toolbarShown || Boolean(tabs);
  const action = React.isValidElement<{ compact?: boolean }>(floatingAction)
    ? React.cloneElement(floatingAction, { compact: toolbarAction })
    : floatingAction;
  const separateAction = Boolean(tabs) && !toolbarAction;
  const [actionHost] = useState(() =>
    Object.assign(document.createElement("span"), {
      className: "resource-index-action-host",
    }),
  );
  const placeAction = useCallback(
    (slot: HTMLElement | null) => slot?.append(actionHost),
    [actionHost],
  );
  const toolbar = (
    <IndexToolbar
      key="index-toolbar"
      page={page}
      leading={tabs}
      showTools={toolbarShown}
      categories={categories}
      filters={filters}
      onChange={onFilters}
      actions={
        separateAction || !action ? undefined : (
          <span className="resource-index-action-host" ref={placeAction} />
        )
      }
    />
  );
  const clearFilters = () => {
    onFilters({
      ...defaultIndexFilters,
      sort: filters.sort,
      direction: filters.direction,
    });
    (
      root.current?.querySelector<HTMLElement>('input[type="search"]') ??
      root.current
    )?.focus();
  };
  const focusRow =
    focusResource &&
    (visible.find((row) =>
      row.skillCopies?.some((copy) => copy.resourceId === focusResource),
    )?.resourceId ??
      focusResource);
  useEffect(() => {
    if (!focusRow) return;
    const target =
      root.current?.querySelector<HTMLElement>(
        `[data-resource-id="${CSS.escape(focusRow)}"]`,
      ) ?? root.current?.querySelector<HTMLElement>('input[type="search"]');
    target?.focus();
    onFocusHandled?.();
  }, [focusRow, onFocusHandled]);
  const discoveryDetails = (
    <details className="resource-load-details">
      <summary>
        <ChevronRightIcon
          className="resource-load-details-chevron"
          size={14}
          aria-hidden="true"
        />
        Details
      </summary>
      {discoveryErrors.map((error) => (
        <p key={error}>{error}</p>
      ))}
    </details>
  );
  return (
    <section
      className={`resource-index${floatingAction && !toolbarAction ? (inlineAction ? " resource-index--inline-action" : " resource-index--floating-action") : ""}`}
      aria-label={collectionNoun(kind)}
      ref={root}
      tabIndex={-1}
    >
      <PageHeading
        warnings={
          list
            ? [
                ...(warnings ?? []),
                ...(discoveryErrors.length > 0 && resources.length > 0
                  ? [discoveryWarning]
                  : []),
              ]
            : warnings
        }
        status={headingStatus}
        actions={refreshButton}
      >
        {heading}
      </PageHeading>
      <div
        className={`resource-index-body${headShown ? " resource-index-body--sticky-toolbar" : ""}`}
      >
        {discovering && resources.length > 0 && (
          <span className="sr-only" role="status">
            Refreshing {noun}…
          </span>
        )}
        {list && filtered && visible.length > 0 && (
          <span className="sr-only" role="status">
            {visible.length}{" "}
            {visible.length === 1 ? page.title.toLocaleLowerCase() : noun}
          </span>
        )}
        {headShown && toolbar}
        {discovering && !resources.length ? (
          <LoadingRegion
            id={`collection:${kind}`}
            label={`Loading ${noun}…`}
            loading
            skeleton={
              list ? (
                <IndexTableSkeleton
                  page={page}
                  showRepository={showRepository}
                  showPerson={showPerson}
                  sort={filters.sort}
                  direction={sortDirection(filters)}
                />
              ) : (
                <CollectionSkeleton />
              )
            }
          >
            <div />
          </LoadingRegion>
        ) : discoveryFailed ? (
          <EmptyState
            illustration={kind}
            title={`Couldn’t load ${noun}`}
            description={`Thencee couldn’t check this Mac for ${noun}.`}
            announce
            details={discoveryDetails}
            actions={
              onRefreshLocal && (
                <Button
                  size="sm"
                  variant="primary"
                  disabled={refreshing}
                  onClick={() => refreshLocal()}
                >
                  <Icon icon={RefreshCwIcon} size="sm" />
                  Try again
                </Button>
              )
            }
          />
        ) : !visible.length ? (
          filtered ? (
            <EmptyState
              illustration="search"
              size="compact"
              title={
                searched
                  ? `No ${noun} match “${searched}”${picked ? " with these filters" : ""}`
                  : `No ${noun} match`
              }
              description={
                searched && picked
                  ? undefined
                  : "Try a different search or clear your filters."
              }
              announce
              actions={
                searched && picked ? (
                  <>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => onFilters({ ...filters, query: "" })}
                    >
                      Clear search
                    </Button>
                    <Button
                      size="sm"
                      variant="tertiary"
                      onClick={() => onFilters(clearFilterPicks(filters))}
                    >
                      Clear filters
                    </Button>
                  </>
                ) : (
                  <Button size="sm" variant="secondary" onClick={clearFilters}>
                    {picked ? "Clear filters" : "Clear search"}
                  </Button>
                )
              }
            />
          ) : (
            <ResourceEmptyState
              kind={kind}
              connected={connected}
              restricted={noAccess}
              actions={
                list && (
                  <>
                    {restrictedEmpty && accessRequest}
                    {!connected && connectButton()}
                  </>
                )
              }
            />
          )
        ) : (
          <IndexTable
            page={page}
            resources={visible}
            user={user}
            memberName={memberName}
            statusOf={statusOf}
            displayTitle={displayTitle}
            showRepository={showRepository}
            showPerson={showPerson}
            sort={filters.sort}
            direction={sortDirection(filters)}
            busy={kind === "skill" ? undefined : loading}
            focusResource={focusRow}
            onOpen={onOpen}
            onRowIntent={rowIntent}
            titleTrailing={(resource) =>
              kind === "session" &&
              isFork(resource) && (
                <GitForkIcon
                  size={12}
                  className="index-table-fork"
                  role="img"
                  aria-label="Forked session"
                />
              )
            }
            titleDetail={(resource) =>
              duplicatePlan(resource)
                ? resource.logicalPath.split("/").slice(-2).join("/")
                : undefined
            }
            peek={(resource) =>
              kind === "skill" ? (
                <SkillPeek
                  skill={resource}
                  summary={skillSummaries[skillSummaryKey(resource)]}
                />
              ) : (
                <ListPeek
                  resource={resource}
                  family={family?.(resource)}
                  showLogicalPath={duplicatePlan(resource)}
                />
              )
            }
          />
        )}
        {!headShown && toolbar}
        {separateAction && action && (
          <div className="resource-index-action" ref={placeAction} />
        )}
      </div>
      {action && createPortal(action, actionHost)}
    </section>
  );
}

const emptyDescriptions: Record<Resource["kind"], string> = {
  session: "Start a chat in your coding tool from a connected folder.",
  memory: "Project instructions and memories found by Thencee appear here.",
  plan: "Plans saved by your coding tools for this project appear here.",
  skill: "Add a skill from your coding tools.",
};

const connectPurposes: Partial<Record<Resource["kind"], string>> = {
  session: "continue shared sessions and share your own",
  memory: "open shared memories in your editor",
  plan: "open shared plans in your editor",
};

function ResourceEmptyState({
  kind,
  connected,
  restricted,
  actions,
}: {
  kind: Resource["kind"];
  connected: boolean;
  restricted?: boolean;
  actions?: React.ReactNode;
}) {
  const noun = collectionNoun(kind);
  if (restricted) {
    return kind === "skill" ? (
      <EmptyState
        title={`Access to shared ${noun} is restricted.`}
        icon={LockIcon}
        size="compact"
        announce
      />
    ) : (
      <EmptyState
        title={`Shared ${noun} are restricted`}
        description={`Your role cannot see ${noun} shared in this project.`}
        icon={LockIcon}
        size="compact"
        announce
        actions={actions}
      />
    );
  }
  return (
    <EmptyState
      title={`No ${noun} yet`}
      description={
        connected
          ? emptyDescriptions[kind]
          : "Items from connected folders appear here."
      }
      illustration={kind}
      announce
      actions={actions}
    />
  );
}
