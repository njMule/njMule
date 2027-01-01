// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { computed, shallowRef } from 'vue';

// Collections opened from outside their dialog: dropped onto the window, or given to njMule as it starts.

/** A collection to open: a file of the browser, or a path on the engine's computer. */
export type GivenCollection = File | string;

const waiting = shallowRef<GivenCollection[]>([]);

/** The collection to show now, if any. */
export const collectionGiven = computed(() => waiting.value[0] ?? null);

/** Whether one shows; closing it shows the next. */
export const collectionOpen = computed({
    get: () => waiting.value.length > 0,
    set: (open) => {
        if (!open) {
            waiting.value = waiting.value.slice(1);
        }
    },
});

/** Whether a file is a collection of links, by its name or path. */
export function isCollection(name: string): boolean {
    return name.toLowerCase().endsWith('.emulecollection');
}

/** Shows the files of each collection in turn, for the user to choose which to download. */
export function openCollections(given: readonly GivenCollection[]): void {
    waiting.value = [...new Set([...waiting.value, ...given])];
}
