// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { shallowRef, watch, type ShallowRef } from 'vue';
import { answer, api, type Schemas } from './api/client';

// The files here, downloads and shared ones, whose names are like another's: perhaps the same one in another version.

export type SimilarFile = Schemas['SimilarFile'];

const MOST = 10;
// Below it names share a word or two, such as the first and a number.
const LEAST_PERCENT = 50;
// Long enough for a selection moved with the arrow keys to rest.
const REST_MS = 300;

/** The files named like the one {@code of} gives, looked for once it has rested on a file; none for null. */
export function useSimilar(of: () => { hash: string; name: string } | null): ShallowRef<SimilarFile[]> {
    const found = shallowRef<SimilarFile[]>([]);
    watch(
        () => {
            const file = of();
            return file === null ? null : ([file.hash, file.name] as const);
        },
        (file, before, onCleanup) => {
            if (file?.[0] === before?.[0] && file?.[1] === before?.[1]) {
                return;
            }
            found.value = [];
            if (file === null) {
                return;
            }
            const [exclude, name] = file;
            let current = true;
            const timer = setTimeout(async () => {
                try {
                    const files = await answer(
                        api().GET('/files/similar', {
                            params: { query: { name, exclude, minPercent: LEAST_PERCENT, limit: MOST } },
                        }),
                    );
                    if (current) {
                        found.value = files;
                    }
                } catch {
                    // None to show.
                }
            }, REST_MS);
            onCleanup(() => {
                current = false;
                clearTimeout(timer);
            });
        },
        { immediate: true },
    );
    return found;
}
