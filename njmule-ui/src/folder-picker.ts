// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { shallowRef } from 'vue';

// A folder chooser backed by the engine's /folders/browse endpoint, used in a browser or a desktop window connected to
// another computer's njMule.

export interface FolderPick {
    title: string;
    initial?: string;
}

export const folderPick = shallowRef<(FolderPick & { answer: (path: string | null) => void }) | null>(null);

/** Asks the user to choose a folder on the engine's computer; null when cancelled. */
export function pickRemoteFolder(title: string, initial?: string): Promise<string | null> {
    return new Promise((resolve) => {
        folderPick.value = {
            title,
            initial,
            answer: (path) => {
                folderPick.value = null;
                resolve(path);
            },
        };
    });
}
