import type { SystemApi } from '$shared/types/system';
import type { AppSettings, MacosPermissionState } from '$shared/types/settings';

export function permissionAlertKey(permission: keyof MacosPermissionState, lost: boolean): keyof AppSettings['alerts'] {
  if (permission === 'screenRecording') return 'macosScreenRecording';
  return lost ? 'macosAccessibilityLost' : 'macosAccessibility';
}

/** Passive checks only. A failed optional check must not block keyboard output. */
export async function readMacosPermissions(system: SystemApi, checkTitles: boolean): Promise<MacosPermissionState> {
  const accessibility = await system.macosAccessibilityGranted();
  const screenRecording = checkTitles ? await system.macosScreenRecordingGranted().catch(() => undefined) : undefined;
  return { accessibility, screenRecording };
}

/** Match the failed operation, since an old permission status can outlive a device error. */
export async function isAccessibilityError(system: SystemApi, error: unknown): Promise<boolean> {
  try {
    const { keyboard } = await system.getSnapshot();
    return keyboard.backend === 'enigoMacos' && keyboard.state === 'permissionRequired'
      && keyboard.detail === (error instanceof Error ? error.message : String(error));
  } catch {
    return false;
  }
}
