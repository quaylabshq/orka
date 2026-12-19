import React, { useMemo } from "react";
import type { ProjectResource } from "../../types.js";
import {
  ActiveFilters,
  FilterMenu,
  SortButton,
  type FilterCategory,
} from "./index-menus.js";
import {
  clearFilterPicks,
  collectionNoun,
  filterCategories,
  sortDirection,
  type IndexFilterKey,
  type IndexFilters,
  type IndexPage,
  type IndexRepository,
} from "./index-pages.js";
import { SearchField } from "../ui/search-field.js";

export function useFilterCategories(
  page: IndexPage,
  resources: ProjectResource[],
  filters: IndexFilters,
  user: string | null,
  memberName: (id: string) => string,
  repositories: IndexRepository[],
): FilterCategory[] {
  return useMemo(
    () =>
      filterCategories(page, resources, filters, {
        user,
        memberName,
        repositories,
      }),
    [page, resources, filters, user, memberName, repositories],
  );
}

export function IndexToolbar({
  page,
  leading,
  showTools,
  categories,
  filters,
  onChange,
  trailing,
  actions,
}: {
  page: IndexPage;
  leading?: React.ReactNode;
  showTools: boolean;
  categories: FilterCategory[];
  filters: IndexFilters;
  onChange: (filters: IndexFilters) => void;
  trailing?: React.ReactNode;
  actions?: React.ReactNode;
}) {
  const noun = collectionNoun(page.kind);
  const setPicks = (category: string, picks: string[]) =>
    onChange({
      ...filters,
      picks: { ...filters.picks, [category as IndexFilterKey]: picks },
    });
  const toggle = (category: string, value: string) => {
    const current =
      categories.find(({ id }) => id === category)?.selected ?? [];
    setPicks(
      category,
      current.includes(value)
        ? current.filter((item) => item !== value)
        : [...current, value],
    );
  };
  const clear = () => onChange(clearFilterPicks(filters));
  const sort = page.sorts.some((option) => option.value === filters.sort)
    ? filters.sort
    : page.defaultSort;
  const head = showTools || Boolean(trailing) || Boolean(leading);
  const end = trailing ? (
    <>
      {trailing}
      {actions}
    </>
  ) : (
    actions
  );
  const tools = (
    <>
      {showTools && (
        <>
          <SearchField
            size="sm"
            value={filters.query}
            onValueChange={(query) => onChange({ ...filters, query })}
            placeholder={`Search ${noun}…`}
            aria-label={`Search ${noun}`}
          />
          <FilterMenu
            categories={categories}
            onToggle={toggle}
            onClear={clear}
          />
          <SortButton
            value={sort}
            direction={sortDirection({ ...filters, sort })}
            options={page.sorts}
            onChange={(next, direction) =>
              onChange({
                ...filters,
                sort: next,
                direction:
                  next === sort ? (direction ?? filters.direction) : undefined,
              })
            }
          />
        </>
      )}
      {end && (
        <div
          className={head ? "index-toolbar-actions" : "resource-index-action"}
        >
          {end}
        </div>
      )}
    </>
  );
  return (
    <div className={head ? "index-head" : undefined}>
      <div
        className={head ? "index-toolbar" : undefined}
        role={head ? "group" : undefined}
        aria-label={head ? `${noun} tools` : undefined}
      >
        {leading ? (
          <>
            {leading}
            <div className="index-toolbar-group">{tools}</div>
          </>
        ) : (
          tools
        )}
      </div>
      {showTools && (
        <ActiveFilters
          categories={categories}
          onRemove={(category) => setPicks(category, [])}
          onClear={clear}
        />
      )}
    </div>
  );
}
