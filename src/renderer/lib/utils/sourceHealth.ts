import type { SourceHealthResponse } from '$shared/types/onlineMidi';

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

function metric(value: unknown) {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : null;
}

function serverError(value: number | null) {
  return value !== null && Number.isInteger(value) && value >= 500 && value < 600 ? value : null;
}

/** A working health route can report a failing upstream. Traffic totals describe past requests. */
export function summarizeHealth(response: SourceHealthResponse) {
  const body = record(response.body);
  const service = record(body.service);
  const upstream = record(service.upstream);
  const upstreamStatus = metric(upstream.httpStatus);
  const failure = serverError(response.httpStatus) ?? serverError(upstreamStatus);
  const endpointOk = response.httpStatus >= 200 && response.httpStatus < 300;
  const upstreamDown = upstream.reachable === false || serverError(upstreamStatus) !== null;
  const unavailable = !endpointOk || upstreamDown || body.status === 'unavailable';
  const status = unavailable ? 'unavailable' : body.status === 'degraded' ? 'degraded' :
    body.status === 'operational' ? 'operational' : 'unknown';
  return {
    status,
    upstreamDown: endpointOk && upstreamDown,
    serverError: failure,
    upstreamStatus,
    upstreamMs: metric(upstream.latencyMs),
    uptimeSeconds: metric(service.uptimeSeconds),
    version: typeof service.version === 'string' ? service.version : null,
    requests: metric(record(body.traffic).totalRequests),
    error: [body.error, upstream.error].find((value): value is string => typeof value === 'string' && !!value.trim()),
  };
}

/** Join simultaneous card and dialog requests, but never serve an old snapshot on refresh. */
export function createHealthReader(
  fetchHealth: (id: string) => Promise<SourceHealthResponse>,
  onStatus: (id: string, serverError: number | null) => void,
) {
  const pending = new Map<string, Promise<SourceHealthResponse>>();
  return (id: string) => {
    const existing = pending.get(id);
    if (existing) return existing;
    const request = fetchHealth(id).then(response => {
      onStatus(id, summarizeHealth(response).serverError);
      return response;
    }).finally(() => pending.delete(id));
    pending.set(id, request);
    return request;
  };
}
