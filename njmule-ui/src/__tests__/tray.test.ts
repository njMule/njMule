// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import type { Connection, Download, RateSample, Status } from '../model/engine';
import { completedOf, glanceOf, stateKey, stateLine, taskbarOf, tooltipOf, type Glance } from '../tray';

const words = (key: string) => `<${key}>`;
const rate = (bytesPerSecond: number) => `${bytesPerSecond} B/s`;

function status(down: number, up: number, free?: number): Status {
    return {
        downloadBytesPerSecond: down,
        uploadBytesPerSecond: up,
        ...(free === undefined ? {} : { freeSpace: { incoming: free, temp: free } }),
    } as unknown as Status;
}

describe('njMule at a glance for the notification area', () => {
    let glance: Glance;
    let text = '';
    let listed: Pick<Download, 'status'>[] = [];
    let sessionCompleted = 0;
    let autoClear = false;
    let shownCompleted = 0;

    it('should keep the last half minute of the rates', () => {
        whenTheGlanceIsTaken(status(10, 5), samples(45));
        thenItDraws(30, 15);
    });

    it('should not know the free space the engine has not told', () => {
        whenTheGlanceIsTaken(status(10, 5), []);
        thenTheFreeSpaceIs(null);
    });

    it('should take the free space where the downloads go', () => {
        whenTheGlanceIsTaken(status(10, 5, 1_000_000), []);
        thenTheFreeSpaceIs(1_000_000);
    });

    it('should tell connected while only Kad is up', () => {
        givenAGlance('disconnected', true);
        whenTheMenuTellsTheState();
        thenTheWordsAre('<IDS_CONNECTED> · ↓ 10 B/s · ↑ 5 B/s');
    });

    it('should tell the menu that a server is being tried', () => {
        givenAGlance('connecting', false);
        whenTheMenuTellsTheState();
        thenTheWordsAre('<IDS_CONNECTING> · ↓ 10 B/s · ↑ 5 B/s');
    });

    it('should tell MiniMule not connected while a server is being tried', () => {
        givenAGlance('connecting', false);
        whenMiniMuleTellsTheState();
        thenTheWordsAre('IDS_NOTCONNECTED');
    });

    it('should give the icon the rates as its tooltip', () => {
        givenAGlance('connected', true);
        whenTheIconTellsTheRates();
        thenTheWordsAre('njMule - <IDS_PW_CON_DOWNLBL>: 10 B/s | <IDS_PW_CON_UPLBL>: 5 B/s');
    });

    it('should count only completed downloads on the list when auto-clear is off', () => {
        givenDownloads(['downloading', 'complete', 'paused', 'complete'], 5, false);
        whenMiniMuleCountsCompletedDownloads();
        thenMiniMuleShowsCompleted(2);
    });

    it('should reset to zero once completed downloads are cleared from the list', () => {
        givenDownloads(['downloading', 'paused'], 3, false);
        whenMiniMuleCountsCompletedDownloads();
        thenMiniMuleShowsCompleted(0);
    });

    it('should count session completions when auto-clear is on', () => {
        givenDownloads(['downloading'], 4, true);
        whenMiniMuleCountsCompletedDownloads();
        thenMiniMuleShowsCompleted(4);
    });

    function samples(count: number): RateSample[] {
        return Array.from({ length: count }, (_, i) => ({ down: i, up: i }));
    }

    function givenAGlance(connection: Connection, online: boolean): void {
        glance = glanceOf(connection, online, status(10, 5), 0, []);
    }

    function givenDownloads(statuses: Download['status'][], completedInSession: number, clearAutomatically: boolean) {
        listed = statuses.map((s) => ({ status: s }));
        sessionCompleted = completedInSession;
        autoClear = clearAutomatically;
    }

    function whenTheGlanceIsTaken(s: Status, rates: RateSample[]): void {
        glance = glanceOf('connected', true, s, 3, rates);
    }

    function whenTheMenuTellsTheState(): void {
        text = stateLine(glance, words, rate);
    }

    function whenMiniMuleTellsTheState(): void {
        text = stateKey(glance, false);
    }

    function whenTheIconTellsTheRates(): void {
        text = tooltipOf(glance, words, rate);
    }

    function whenMiniMuleCountsCompletedDownloads(): void {
        shownCompleted = completedOf(listed, sessionCompleted, autoClear);
    }

    function thenItDraws(count: number, oldest: number): void {
        expect(glance.rates).toHaveLength(count);
        expect(glance.rates[0]?.down).toBe(oldest);
    }

    function thenTheFreeSpaceIs(expected: number | null): void {
        expect(glance.free).toBe(expected);
    }

    function thenTheWordsAre(expected: string): void {
        expect(text).toBe(expected);
    }

    function thenMiniMuleShowsCompleted(expected: number): void {
        expect(shownCompleted).toBe(expected);
    }
});

describe('the downloads on the taskbar', () => {
    type Listed = Parameters<typeof taskbarOf>[0][number];
    let listed: Listed[] = [];
    let taskbar: ReturnType<typeof taskbarOf> = null;

    it('should show how far the running downloads are, whatever the paused ones', () => {
        givenDownloads(['downloading', 100, 50], ['paused', 100, 0], ['complete', 100, 100]);
        whenTheTaskbarIsDrawn();
        thenItShows(50, 'running');
    });

    it('should show the paused downloads once none runs', () => {
        givenDownloads(['paused', 100, 20], ['complete', 100, 100]);
        whenTheTaskbarIsDrawn();
        thenItShows(20, 'paused');
    });

    it.each(['error', 'no_space'] as const)('should show an error while a download is in %s', (status) => {
        givenDownloads(['downloading', 100, 50], [status, 100, 10]);
        whenTheTaskbarIsDrawn();
        thenItShows(50, 'error');
    });

    it('should show nothing without a download to go on with', () => {
        givenDownloads(['complete', 100, 100], ['stopped', 100, 10], ['downloading', 0, 0]);
        whenTheTaskbarIsDrawn();
        thenItShowsNothing();
    });

    function givenDownloads(...all: [Listed['status'], number, number][]): void {
        listed = all.map(([status, size, completed]) => ({ status, size, completed }));
    }

    function whenTheTaskbarIsDrawn(): void {
        taskbar = taskbarOf(listed);
    }

    function thenItShows(progress: number, state: string): void {
        expect(taskbar).toEqual({ progress, state });
    }

    function thenItShowsNothing(): void {
        expect(taskbar).toBeNull();
    }
});
