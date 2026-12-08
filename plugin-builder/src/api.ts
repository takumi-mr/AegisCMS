import type {
  PluginInfo,
  InvokeRequest,
  InvokeResponse,
  BuildResponse,
  BuildStatus,
  PreviewRequest,
  PreviewResponse,
} from './types.ts';

const WRITE_HEADER = 'x-aegis-dev';

export async function fetchPluginInfo(): Promise<PluginInfo> {
  const res = await fetch('/__dev/api/plugin');
  if (!res.ok) {
    throw new Error(`Failed to fetch plugin info: ${res.statusText}`);
  }
  return res.json();
}

export async function fetchFixtures(): Promise<Record<string, unknown>> {
  const res = await fetch('/__dev/api/fixtures');
  if (!res.ok) {
    throw new Error(`Failed to fetch fixtures: ${res.statusText}`);
  }
  return res.json();
}

export async function invokeHook(req: InvokeRequest): Promise<InvokeResponse> {
  const res = await fetch('/__dev/api/invoke', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      [WRITE_HEADER]: '1',
    },
    body: JSON.stringify(req),
  });
  if (!res.ok) {
    const errorText = await res.text();
    throw new Error(`Failed to invoke hook: ${res.status} - ${errorText}`);
  }
  return res.json();
}

export async function pollVersion(since?: number): Promise<number> {
  const url = since !== undefined ? `/__dev/version?since=${since}` : '/__dev/version';
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`Failed to poll version: ${res.status}`);
  }
  const data = await res.json();
  return data.version;
}

export async function triggerBuild(): Promise<BuildResponse> {
  const started = Date.now();
  const res = await fetch('/__dev/api/build', {
    method: 'POST',
    headers: {
      [WRITE_HEADER]: '1',
    },
  });
  if (!res.ok) {
    const errorText = await res.text();
    throw new Error(`Failed to trigger build: ${res.status} - ${errorText}`);
  }
  const status: BuildStatus = await res.json();
  // The server answers when the build has finished. Without a command nothing was built
  const error = status.command ? status.last_error : 'No build command was found for this plugin';
  return {
    success: error === null,
    duration_ms: Date.now() - started,
    output: status.command ? `$ ${status.command}` : '',
    error,
  };
}

export async function generatePreview(hook: string, output: unknown): Promise<string> {
  const payload: PreviewRequest = { hook, output };
  const res = await fetch('/__dev/api/preview', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      [WRITE_HEADER]: '1',
    },
    body: JSON.stringify(payload),
  });
  if (!res.ok) {
    const errorText = await res.text();
    throw new Error(`Failed to generate preview: ${res.status} - ${errorText}`);
  }
  const data: PreviewResponse = await res.json();
  return data.html;
}
