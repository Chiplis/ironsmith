// Keep the renderer's original keys for image sizing, SVG corrections and
// historical calibration. Only the last hop to fetch uses a local URL.
export function assetKey(url) {
  if (url.startsWith('https://svgs.scryfall.io/sets/')) return url.split('?')[0];
  return url.replace(
    /^https:\/\/cdn\.jsdelivr\.net\/gh\/([^/]+\/[^/]+)@([a-f0-9]{40})\//,
    'https://raw.githubusercontent.com/$1/$2/',
  );
}

export function localAssetFetcher(base, files) {
  return (url, options) => {
    const key = assetKey(url);
    const file = Object.hasOwn(files, key) && files[key];
    // Custom artwork, card scans, blob URLs and unknown future sources pass through.
    const source = file ? new URL('../shared/' + file, base).href : url;
    return fetch(source, { ...options, mode: 'cors', ...(file ? { cache: 'force-cache' } : {}) });
  };
}
