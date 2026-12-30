// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { shallowRef } from 'vue';

// A folder and file chooser backed by the engine's /folders/browse endpoint, used in a browser or a desktop window
// connected to another computer's njMule.

export type RemotePick =
    | {
          mode: 'folder';
          title: string;
          initial?: string;
          answer: (path: string | null) => void;
      }
    | {
          mode: 'files';
          title: string;
          initial?: string;
          answer: (paths: string[]) => void;
      };

export const folderPick = shallowRef<RemotePick | null>(null);

/** Asks the user to choose a folder on the engine's computer; null when cancelled. */
export function pickRemoteFolder(title: string, initial?: string): Promise<string | null> {
    return new Promise((resolve) => {
        folderPick.value = {
            mode: 'folder',
            title,
            initial,
            answer: (path) => {
                folderPick.value = null;
                resolve(path);
            },
        };
    });
}

/** Asks the user to choose one or more files on the engine's computer; empty when cancelled. */
export function pickRemoteFiles(title: string, initial?: string): Promise<string[]> {
    return new Promise((resolve) => {
        folderPick.value = {
            mode: 'files',
            title,
            initial,
            answer: (paths) => {
                folderPick.value = null;
                resolve(paths);
            },
        };
    });
}
