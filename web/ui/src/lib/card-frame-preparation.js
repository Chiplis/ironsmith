import { resolveScryfallEnglishPrinting, resolveScryfallFlavorText, resolveScryfallPrintingMetadata, resolveScryfallSetSymbol } from './scryfall';
import { cardImageUri } from './card-image-variants.js';
import { fullCardImageUrl, placedFrameStyle, preloadCardFrameSource } from './card-frame-colors';
import { sampleCardFrameColors } from './card-frame-processing';
import { cardTypography } from './card-typography';
import {registrationForImage, registrationForPrinting, registrationGeometryIsUsable} from './card-region-layout';

const preparations = new Map();
const isBasicLand = typeLine => {
  const types = String(typeLine || '').split(/[—–]/)[0];
  return /\bbasic\b/i.test(types) && /\bland\b/i.test(types);
};
const isSaga = typeLine => /\bsaga\b/i.test(String(typeLine || ''));
export const cardFramePreparationKey = (imageUrl, typeLine) => `${imageUrl}|${isBasicLand(typeLine)}|${isSaga(typeLine)}`;

export function cachedCardFrame(imageUrl, typeLine = '') {
  return preparations.get(cardFramePreparationKey(imageUrl, typeLine))?.result || null;
}

async function decodeImage(url) {
  if (!url) return;
  const image = new Image();
  image.referrerPolicy = 'no-referrer';
  image.src = url;
  await image.decode();
  return image;
}

// A card scan is portrait and close to 63x88 mm. Anything else (an art crop,
// a square avatar, a banner) is artwork for the frame's art box, not a
// printing the containers could be laid over.
function cardShapedImage(image) {
  const width = image?.naturalWidth || 0, height = image?.naturalHeight || 0;
  if (!width || !height) return null;
  const ratio = width / height;
  return ratio > .62 && ratio < .82 ? {width, height} : null;
}

// Masking needs pixel access, which only the Scryfall scans grant. Every other
// image still gets a frame: a card-shaped one carries the live containers at
// conventional proportions, and anything else (including no image at all) gets
// the placeholder frame the renderer draws itself, with no assets to wait for.
// A Scryfall image is left alone either way: unsampled or not, it is the
// card's own printing and its printed face is the truth about it.
async function unsampledFrameStyle(imageUrl, printing, reason) {
  if (/^https:\/\/cards\.scryfall\.io\//.test(imageUrl)) return null;
  const image = await decodeImage(imageUrl).catch(() => null);
  const scan = cardShapedImage(image);
  if (!scan) return {'--source-frame-status': 'placeholder', '--source-frame-fallback-reason': reason};
  return {
    ...placedFrameStyle({'--printed-scan-width': scan.width, '--printed-scan-height': scan.height}, scan, printing, reason),
    '--source-frame-image': `url("${imageUrl}")`,
  };
}

async function prepareTypography(printing) {
  const typography = cardTypography(printing || {});
  const weight = name => name === 'rules' ? 400 : name === 'stats' ? typography.style['--card-stats-weight'] : typography.titleWeight;
  const sections = ['title', 'type', 'rules', 'stats'];
  await Promise.allSettled([
    ...sections.map(name => document.fonts.load(`${weight(name)} 100px ${typography[name]}`)),
    document.fonts.load(`italic 400 100px ${typography.rules}`),
  ]);
  const ctx = document.createElement('canvas').getContext('2d');
  const style = {...typography.style};
  for (const name of sections) {
    ctx.font = `${weight(name)} 100px ${typography[name]}`;
    const metrics = ctx.measureText(name === 'stats' ? '0' : 'x');
    style[`--card-${name}-glyph-ratio`] = Math.max(.3, (metrics.actualBoundingBoxAscent + metrics.actualBoundingBoxDescent) / 100);
  }
  return {...typography, printingReady: true, style};
}

// A single cached preparation serves hover prewarming and the mounted frame.
// Publish one complete bundle, including failed-request fallbacks, so React
// never reveals a mixture of the default and final printing styles.
export function prepareCardFrame(imageUrl, typeLine = '') {
  const key = cardFramePreparationKey(imageUrl, typeLine);
  if (preparations.has(key)) {
    const entry = preparations.get(key);
    preparations.delete(key);
    preparations.set(key, entry);
    return entry.promise;
  }
  const entry = { promise: null, result: null };
  const request = (async () => {
    void preloadCardFrameSource(imageUrl);
    const art = decodeImage(imageUrl).then(() => true, () => false);
    const flavor = resolveScryfallFlavorText(imageUrl).catch(() => '');
    const printing = await resolveScryfallPrintingMetadata(imageUrl);
    // Saga chapter layouts always use our own frame, even when the printing
    // has a registered layout. Keep the displayed face's art and typography.
    if (isSaga(typeLine) || isSaga(printing?.type_line) || printing?.layout === 'saga') {
      const [typography, flavorText, artReady] = await Promise.all([
        prepareTypography(printing), flavor, art,
      ]);
      const result = {
        key, registration: null, printing, imageUrl,
        originalImageUrl: fullCardImageUrl(imageUrl) || imageUrl,
        style: {'--source-frame-status': 'placeholder', '--source-frame-fallback-reason': 'layout-saga'},
        typography, flavorText, artReady,
      };
      entry.result = result;
      return result;
    }
    const typographyRequest = prepareTypography(printing);
    const setSymbolRequest = resolveScryfallSetSymbol(printing);
    let preparedTypography = await typographyRequest;
    let framePrinting = printing;
    const [reviewed, history] = await Promise.all([import('./card-region-catalog.generated.js'), import('./card-region-history.generated.js')]);
    const catalog = [...reviewed.default, ...history.default];
    const scanUrl = fullCardImageUrl(imageUrl);
    let registration = registrationForImage(catalog, scanUrl);
    // Localized art resolves to the same printing in another language. Its
    // registration was made on the pinned scan, so the frame masks and shows
    // that scan while every text field carries the live (translated) wording.
    let registeredScanUrl = registration ? scanUrl : '';
    if (!registration && printing) {
      registration = registrationForPrinting(catalog, printing, scanUrl);
      if (registration) registeredScanUrl = registration.source;
    }
    const invalidRegistration = registration && !registrationGeometryIsUsable(registration);
    if (invalidRegistration) {
      // A rejected old registration must not hide a newer usable observation
      // of the same printing. Keep reviewed data first among valid candidates.
      const usable = catalog.filter(registrationGeometryIsUsable);
      registration = registrationForImage(usable, scanUrl)
        || (printing && registrationForPrinting(usable, printing, scanUrl));
      registeredScanUrl = registration?.source || '';
    }
    const registeredScan = registeredScanUrl && registeredScanUrl !== scanUrl
      ? decodeImage(registeredScanUrl).then(() => true, () => false) : Promise.resolve(true);
    // An unusable registration is not a reason to stop: the pixel pipeline
    // still masks the scan, or places its containers over it.
    let style = registration ? {} : await sampleCardFrameColors(scanUrl, {
      typography: preparedTypography, printing, setSymbolUrl: await setSymbolRequest,
    });
    if (invalidRegistration && style) style['--registration-fallback-reason'] = 'registration-geometry';
    // A sampling failure on a real scan is transient and left uncached below,
    // but an image we can never sample is answered once and for all here.
    if (!registration && !style && !scanUrl) {
      style = await unsampledFrameStyle(imageUrl, printing, imageUrl ? 'unsampled-art' : 'no-art') || style;
    }
    // Retry offscreen, publishing only a complete mask. The stage's preview
    // continues to use imageUrl, and a failed English attempt leaves the
    // original localized fallback intact (including its typography/flavor).
    if (!registration && style?.['--source-frame-status'] !== 'masked' && printing?.lang && printing.lang !== 'en') {
      try {
        const english = await resolveScryfallEnglishPrinting(imageUrl, printing);
        const englishUrl = cardImageUri(english?.image_uris, 'normal');
        if (englishUrl && englishUrl !== scanUrl) {
          const englishTypography = await prepareTypography(english);
          const englishStyle = await sampleCardFrameColors(englishUrl, {
            typography: englishTypography, printing: english,
            setSymbolUrl: await resolveScryfallSetSymbol(english),
          });
          if (englishStyle?.['--source-frame-status'] === 'masked') {
            style = englishStyle;
            preparedTypography = englishTypography;
            framePrinting = english;
          }
        }
      } catch { /* Preserve the translated original if the retry is unavailable. */ }
    }
    // CSS backgrounds and border images have their own decode step, even
    // after the canvas work has produced their data URLs.
    const urls = new Set(Object.values(style || {}).flatMap(value =>
      Array.from(String(value).matchAll(/url\("([^"]+)"\)/g), match => match[1])
    ));
    const [flavorText, artReady] = await Promise.all([
      flavor, art, registeredScan,
      Promise.allSettled([...urls].map(decodeImage)),
    ]);
    const result = {key, registration, printing: framePrinting, imageUrl, originalImageUrl: registeredScanUrl || scanUrl || imageUrl, style, typography: preparedTypography, flavorText, artReady};
    if (fullCardImageUrl(imageUrl) && !style) {
      if (preparations.get(key) === entry) preparations.delete(key);
    } else entry.result = result;
    return result;
  })().catch(error => {
    if (preparations.get(key) === entry) preparations.delete(key);
    throw error;
  });
  entry.promise = request;
  preparations.set(key, entry);
  if (preparations.size > 48) preparations.delete(preparations.keys().next().value);
  return request;
}
