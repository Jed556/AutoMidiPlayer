import type { ModelChoice } from './types/converter';

export interface LicenseInfo {
  name: string;
  version: string;
  licenseName: string;
  url: string;
  licenseText: string;
  kind?: string;
  order?: number;
  notice?: string;
  noticeUrl?: string;
}

/** Custom model notices come from the cached add-on manifest or GGUF
 * metadata. Distinct links can describe the same licensed model. */
export function linkedModelLicenses(choices: ModelChoice[]): LicenseInfo[] {
  const list = new Map<string, LicenseInfo>();
  for (const { entry, local, published } of choices) {
    const source = local ?? published;
    const terms = entry.license;
    if (!source || !terms || !terms.url.startsWith('https://') || !terms.noticeUrl.startsWith('https://')) continue;
    const name = source.name === entry.name ? entry.name : source.name + ' · ' + entry.name;
    const version = entry.revision.length > 20 ? entry.revision.slice(0, 12) : entry.revision;
    let key = name + '@' + version;
    const existing = list.get(key);
    if (existing?.url === terms.url && existing.licenseName === terms.id && existing.notice === terms.attribution &&
        existing.noticeUrl === terms.noticeUrl) continue;
    let n = 1;
    let label = name;
    while (list.has(key)) {
      label = name + ' (' + ++n + ')';
      key = label + '@' + version;
    }
    list.set(key, {
      name: label, version, kind: 'model', licenseName: terms.id, url: terms.url,
      notice: terms.attribution, noticeUrl: terms.noticeUrl, licenseText: '',
    });
  }
  return [...list.values()];
}

/** Keep separately licensed model weights apart from software and resource notices. */
export function groupLicenses(entries: LicenseInfo[]) {
  const models = entries.filter(entry => entry.kind === 'model')
    .sort((a, b) => (a.order ?? Number.MAX_SAFE_INTEGER) - (b.order ?? Number.MAX_SAFE_INTEGER));
  const software = entries.filter(entry => entry.kind !== 'model');
  return [
    { title: 'about.aiModels', isModelGroup: true, entries: models },
    { title: 'about.openSourceLicenses', isModelGroup: false, entries: software },
  ].filter(group => group.entries.length);
}

/** Read the index and shared full notices in THIRD-PARTY-LICENSES.md. */
export function parseLicenseMarkdown(markdown: string): LicenseInfo[] {
  const normalized = markdown.replaceAll('\r\n', '\n');
  const texts = new Map<string, string>();
  const pattern = /<!-- amp-license-text: ([a-f0-9]+) -->\s*\n### [^\n]+\n\n(`{3,})text\n([\s\S]*?)\n\2(?=\n|$)/g;
  for (const match of normalized.matchAll(pattern)) texts.set(match[1], match[3]);
  const entries: LicenseInfo[] = [];
  const seen = new Set<string>();
  for (const match of normalized.matchAll(/<!-- amp-license: (.+) -->/g)) {
    const { textId, ...entry } = JSON.parse(match[1]);
    if (!entry.name || typeof entry.version !== 'string' || !entry.licenseName
      || typeof entry.url !== 'string' || (entry.url && !entry.url.startsWith('https://')) || !texts.has(textId)) {
      throw new Error(`Invalid license entry: ${entry.name ?? 'unknown'}`);
    }
    const key = `${entry.name}@${entry.version}`;
    if (seen.has(key)) throw new Error(`Duplicate license entry: ${key}`);
    seen.add(key);
    entries.push({ ...entry, licenseText: texts.get(textId)! });
  }
  return entries.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version, undefined, { numeric: true }));
}
