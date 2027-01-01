// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { answer, api, endpoint } from './api/client';
import type { Platform } from './platform';

// What an AI assistant needs in its configuration to reach this njMule.

/** What stands in the entry for the API token, which the interface never shows. */
export const TOKEN_PLACE = 'YOUR_API_TOKEN';

/** The entry of a client that starts a program of this computer. */
export function startedEntry(command: string, args: string[]): string {
    return entry({ command, args });
}

/** The entry of a client that calls the web interface, from the address of the API. */
export function calledEntry(api: string): string {
    const url = api.replace(/\/api\/v1\/?$/, '') + '/mcp';
    return entry({ type: 'http', url, headers: { Authorization: `Bearer ${TOKEN_PLACE}` } });
}

/** The entry for this interface: the desktop app on its own njMule has the program beside it. */
export async function mcpEntry(platform: Platform | undefined): Promise<string> {
    if (platform?.desktop && !platform.elsewhere()) {
        const { command, args } = await answer(api().GET('/mcp/command'));
        return startedEntry(command, args);
    }
    return calledEntry(new URL(endpoint().url, window.location.href).toString());
}

function entry(server: object): string {
    return JSON.stringify({ mcpServers: { njmule: server } }, null, 2);
}
