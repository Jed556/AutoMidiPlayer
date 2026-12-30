import type { AppSettings } from '$shared/types/settings';

function timedIntervals(t: (key: string) => string) {
  return [
    { value: '10min', label: t('settings.freq10Min') },
    { value: 'hourly', label: t('settings.freqHourly') },
    { value: 'daily', label: t('settings.freqDaily') },
    { value: 'weekly', label: t('settings.freqWeekly') },
  ] as const;
}

/** Keep onboarding and Settings on the same localized update schedules. */
export function getUpdateCheckFrequencyOptions(t: (key: string) => string): {
  value: AppSettings['updateCheckFrequency'];
  label: string;
}[] {
  return [
    ...timedIntervals(t),
    { value: 'launch', label: t('settings.freqLaunch') },
  ];
}

export function getCatalogRefreshOptions(t: (key: string) => string): {
  value: AppSettings['midiTranscription']['catalogRefreshInterval'];
  label: string;
}[] {
  return [
    { value: 'everyOpen', label: t('converter.everyOpen') },
    ...timedIntervals(t),
    { value: 'manual', label: t('converter.manualOnly') },
  ];
}
