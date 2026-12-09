// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { ColumnOrderState, ColumnSizingState, ColumnVisibilityState, SortingState } from '@tanstack/vue-table';
import { ref, type Ref } from 'vue';

// A table's layout (column visibility, order, widths and last sorting), shared among all instances with the same name
// — such as open search tabs — and kept in localStorage for the next start.

export interface TableLayout {
    sorting?: SortingState;
    visibility?: ColumnVisibilityState;
    sizing?: ColumnSizingState;
    order?: ColumnOrderState;
}

export interface SharedTableLayout {
    visibility: Ref<ColumnVisibilityState>;
    sizing: Ref<ColumnSizingState>;
    order: Ref<ColumnOrderState>;
    readonly sorting: SortingState;
    save: () => void;
    saveSorting: (sorting: SortingState) => void;
}

interface Entry {
    visibility: Ref<ColumnVisibilityState>;
    sizing: Ref<ColumnSizingState>;
    order: Ref<ColumnOrderState>;
    sorting: SortingState;
}

const layouts = new Map<string, Entry>();

function storageKey(name: string): string {
    return `njmule.table.${name}`;
}

function readLayout(name: string): TableLayout {
    try {
        return JSON.parse(localStorage.getItem(storageKey(name)) ?? '{}') as TableLayout;
    } catch {
        return {};
    }
}

function writeLayout(name: string, layout: TableLayout): void {
    try {
        localStorage.setItem(storageKey(name), JSON.stringify(layout));
    } catch {
        // Kept until the window closes.
    }
}

/**
 * Returns the shared layout state for all tables named {@code name}, reading {@code localStorage} on first use and
 * merging {@code defaults} for columns not yet saved.
 */
export function tableLayout(name: string, defaults: ColumnVisibilityState): SharedTableLayout {
    let entry = layouts.get(name);
    if (entry === undefined) {
        const saved = readLayout(name);
        entry = {
            visibility: ref<ColumnVisibilityState>({ ...defaults, ...saved.visibility }),
            sizing: ref<ColumnSizingState>(saved.sizing ?? {}),
            order: ref<ColumnOrderState>(saved.order ?? []),
            sorting: saved.sorting ?? [],
        };
        layouts.set(name, entry);
    } else {
        const missing = Object.entries(defaults).filter(([id]) => !(id in entry!.visibility.value));
        if (missing.length > 0) {
            entry.visibility.value = { ...Object.fromEntries(missing), ...entry.visibility.value };
        }
    }
    const current = entry;
    const persist = (): void => {
        writeLayout(name, {
            sorting: current.sorting,
            visibility: current.visibility.value,
            sizing: current.sizing.value,
            order: current.order.value,
        });
    };
    return {
        visibility: current.visibility,
        sizing: current.sizing,
        order: current.order,
        get sorting(): SortingState {
            return current.sorting;
        },
        save: persist,
        saveSorting(sorting: SortingState): void {
            current.sorting = sorting;
            persist();
        },
    };
}

/** Clears the in-memory table layout cache, for tests. */
export function resetTableLayouts(): void {
    layouts.clear();
}
