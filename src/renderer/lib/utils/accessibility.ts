import type { SystemApi } from '$shared/types/system';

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
