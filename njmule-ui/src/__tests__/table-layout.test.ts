// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { beforeEach, describe, expect, it } from 'vitest';
import { resetTableLayouts, tableLayout, type SharedTableLayout } from '../ui/table-layout';

describe('table layout', () => {
    let first!: SharedTableLayout;
    let second!: SharedTableLayout;

    beforeEach(() => {
        localStorage.clear();
        resetTableLayouts();
    });

    it('should share column visibility changes between open tables with the same name', () => {
        givenTwoTablesOpen('search', { hash: false, codec: false });
        whenTheFirstTableHides('size');
        thenTheSecondTableSees({ hash: false, codec: false, size: false });
    });

    it('should keep saved visibility across restarts and apply defaults for new hidden columns', () => {
        givenSavedLayout('search', { visibility: { size: false, codec: true } });
        whenTheTableOpensAfterRestart('search', { hash: false, codec: false });
        thenTheFirstTableSees({ hash: false, size: false, codec: true });
    });

    it('should persist visibility changes to localStorage when saved', () => {
        givenTwoTablesOpen('search', { hash: false });
        whenTheFirstTableHides('complete');
        thenTheReloadedTableSees('search', { hash: false }, { hash: false, complete: false });
    });

    it('should keep shared visibility when another tab saves its sorting', () => {
        givenTwoTablesOpen('search', { hash: false });
        givenTheFirstTableHid('type');
        whenTheSecondTableSortsBy('sources', true);
        thenTheReloadedTableSees('search', { hash: false }, { hash: false, type: false });
        thenTheReloadedSortingIs('search', [{ id: 'sources', desc: true }]);
    });

    function givenTwoTablesOpen(name: string, defaults: Record<string, boolean>): void {
        first = tableLayout(name, defaults);
        second = tableLayout(name, defaults);
    }

    function givenTheFirstTableHid(column: string): void {
        first.visibility.value = { ...first.visibility.value, [column]: false };
        first.save();
    }

    function givenSavedLayout(name: string, saved: object): void {
        localStorage.setItem(`njmule.table.${name}`, JSON.stringify(saved));
    }

    function whenTheFirstTableHides(column: string): void {
        first.visibility.value = { ...first.visibility.value, [column]: false };
        first.save();
    }

    function whenTheSecondTableSortsBy(id: string, desc: boolean): void {
        second.saveSorting([{ id, desc }]);
    }

    function whenTheTableOpensAfterRestart(name: string, defaults: Record<string, boolean>): void {
        resetTableLayouts();
        first = tableLayout(name, defaults);
    }

    function thenTheFirstTableSees(expected: Record<string, boolean>): void {
        expect(first.visibility.value).toEqual(expected);
    }

    function thenTheSecondTableSees(expected: Record<string, boolean>): void {
        expect(second.visibility.value).toEqual(expected);
    }

    function thenTheReloadedTableSees(
        name: string,
        defaults: Record<string, boolean>,
        expected: Record<string, boolean>,
    ): void {
        resetTableLayouts();
        expect(tableLayout(name, defaults).visibility.value).toEqual(expected);
    }

    function thenTheReloadedSortingIs(name: string, expected: { id: string; desc: boolean }[]): void {
        resetTableLayouts();
        expect(tableLayout(name, {}).sorting).toEqual(expected);
    }
});
