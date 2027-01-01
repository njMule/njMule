// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { effectScope, nextTick, shallowRef, type EffectScope, type ShallowRef } from 'vue';
import { type SimilarFile, useSimilar } from '../similar';

type Chosen = { hash: string; name: string };

const asked = vi.hoisted(() => [] as { exclude: string; resolve: (files: unknown[]) => void }[]);

vi.mock('../api/client', () => ({
    api: () => ({
        GET: (_path: string, { params }: { params: { query: { exclude: string } } }) =>
            new Promise((resolve) => asked.push({ exclude: params.query.exclude, resolve })),
    }),
    answer: (reply: Promise<unknown>) => reply,
}));

describe('the files named like the chosen one', () => {
    let scope: EffectScope;
    let chosen: ShallowRef<Chosen | null>;
    let found: ShallowRef<SimilarFile[]>;

    beforeEach(() => {
        vi.useFakeTimers();
        asked.length = 0;
        chosen = shallowRef<Chosen | null>(null);
        scope = effectScope();
        found = scope.run(() => useSimilar(() => chosen.value))!;
    });

    afterEach(() => {
        scope.stop();
        vi.useRealTimers();
    });

    it('should be looked for only once the choice rests', async () => {
        await givenChosenFor('A', 100);
        await whenItIsChosenFor('B', 1000);
        thenTheseWereAskedFor(['B']);
    });

    it('should not be looked for again while the same file changes', async () => {
        await givenChosenFor('A', 1000);
        await whenItIsChosenFor('A', 1000);
        thenTheseWereAskedFor(['A']);
    });

    it('should leave out an answer on a file no longer chosen', async () => {
        await givenChosenFor('A', 1000);
        await givenChosenFor('B', 1000);
        await whenTheAnswerComesFor('A');
        thenItShows([]);
    });

    it('should show what is found', async () => {
        await givenChosenFor('A', 1000);
        await whenTheAnswerComesFor('A');
        thenItShows(['like A']);
    });

    async function givenChosenFor(hash: string, milliseconds: number): Promise<void> {
        chosen.value = { hash, name: `file ${hash}` };
        await nextTick();
        await vi.advanceTimersByTimeAsync(milliseconds);
    }

    async function whenItIsChosenFor(hash: string, milliseconds: number): Promise<void> {
        await givenChosenFor(hash, milliseconds);
    }

    async function whenTheAnswerComesFor(hash: string): Promise<void> {
        asked.find((one) => one.exclude === hash)!.resolve([{ name: `like ${hash}` }]);
        await vi.advanceTimersByTimeAsync(0);
    }

    function thenTheseWereAskedFor(hashes: string[]): void {
        expect(asked.map((one) => one.exclude)).toEqual(hashes);
    }

    function thenItShows(names: string[]): void {
        expect(found.value.map((file) => file.name)).toEqual(names);
    }
});
