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
  const upstream = record(response.device ?? service.upstream);
  const upstreamStatus = metric(upstream.httpStatus);
  const failure = serverError(response.httpStatus) ?? serverError(upstreamStatus) ??
    serverError(metric(record(service.upstream).httpStatus));
  const endpointOk = response.httpStatus >= 200 && response.httpStatus < 300;
  const upstreamDown = upstream.reachable === false || serverError(upstreamStatus) !== null;
  const deviceOnline = !!response.device && upstream.reachable === true;
  const unavailable = !endpointOk || upstreamDown || (!deviceOnline && body.status === 'unavailable') || failure !== null;
  const status = unavailable ? 'unavailable' : body.status === 'degraded' ? 'degraded' :
    deviceOnline || body.status === 'operational' ? 'operational' : 'unknown';
  const verificationRequired = response.verificationRequired === true || record(response.device).verificationRequired === true;
  const statusLabel = verificationRequired ? 'verificationRequired' : endpointOk && upstreamDown ? 'upstreamDown' :
    endpointOk && deviceOnline ? 'localFallback' : status;
  return {
    status,
    statusLabel,
    verificationRequired,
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
  fetchHealth: (id: string, interactive: boolean) => Promise<SourceHealthResponse>,
  onStatus: (id: string, serverError: number | null, localFallback: boolean) => void,
  pendingVerification: Set<string>,
) {
  const pending = new Map<string, Promise<SourceHealthResponse>>();
  const latest = new Map<string, Promise<SourceHealthResponse>>();
  return (id: string, interactive = false) => {
    const key = JSON.stringify([id, interactive]);
    const existing = pending.get(key);
    if (existing) return existing;
    const request = fetchHealth(id, interactive).then(response => {
      // A background check overlapping verification can still see the old challenge.
      if (latest.get(id) !== request) return response;
      const summary = summarizeHealth(response);
      const localFallback = summary.statusLabel === 'localFallback';
      if (summary.verificationRequired) pendingVerification.add(id);
      else if (summary.status !== 'unavailable' || localFallback) pendingVerification.delete(id);
      onStatus(id, summary.serverError, localFallback);
      return response;
    }).finally(() => {
      pending.delete(key);
      if (latest.get(id) === request) latest.delete(id);
    });
    if (interactive || !pending.has(JSON.stringify([id, true]))) latest.set(id, request);
    pending.set(key, request);
    return request;
  };
}
