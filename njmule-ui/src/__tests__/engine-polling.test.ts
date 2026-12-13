// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { pollOnce, shouldReloadShared, type Status } from '../model/engine';

describe('periodic polling guard', () => {
    let starts = 0;
    let resolveFirst: (() => void) | undefined;

    it('should skip overlapping polls for the same key until the previous one settles', async () => {
        givenAPendingPoll('status');

        whenPolledAgain('status');

        thenStartsWere(1);

        await whenThePendingPollSettles();
        whenPolledAgain('status');

        thenStartsWere(2);
    });

    it('should allow independent keys to poll concurrently', async () => {
        givenAPendingPoll('downloads');

        whenPolledAgain('uploads');

        thenStartsWere(2);

        await whenThePendingPollSettles();
    });

    function givenAPendingPoll(key: string): void {
        starts = 0;
        resolveFirst = undefined;
        pollOnce(key, () => {
            starts++;
            return new Promise<void>((resolve) => {
                resolveFirst = resolve;
            });
        });
    }

    function whenPolledAgain(key: string): void {
        pollOnce(key, async () => {
            starts++;
        });
    }

    async function whenThePendingPollSettles(): Promise<void> {
        resolveFirst?.();
        await Promise.resolve();
        await Promise.resolve();
    }

    function thenStartsWere(expected: number): void {
        expect(starts).toBe(expected);
    }
});

describe('reloading shared files on status changes', () => {
    let reload = false;

    it('should not reload on every status tick while hashing is still running', () => {
        const previous = statusWith(100, { file: 'a.bin', remaining: 500 });
        const current = statusWith(101, { file: 'b.bin', remaining: 499 });

        whenChecked(previous, current);

        thenReloadIs(false);
    });

    it('should reload immediately once hashing finishes', () => {
        const previous = statusWith(599, { file: 'last.bin', remaining: 1 });
        const current = statusWith(600, undefined);

        whenChecked(previous, current);

        thenReloadIs(true);
    });

    it('should reload when the shared file count changes outside a hashing batch', () => {
        const previous = statusWith(600, undefined);
        const current = statusWith(601, undefined);

        whenChecked(previous, current);

        thenReloadIs(true);
    });

    function statusWith(sharedFiles: number, hashing: Status['hashing']): Status {
        return { sharedFiles, hashing } as Status;
    }

    function whenChecked(previous: Status | null, current: Status): void {
        reload = shouldReloadShared(previous, current);
    }

    function thenReloadIs(expected: boolean): void {
        expect(reload).toBe(expected);
    }
});
