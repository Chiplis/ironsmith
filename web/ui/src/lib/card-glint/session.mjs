import {CardGlintRenderQueue} from './render-queue.mjs';
import {CardGlintImageCache} from './image-cache.mjs';
import {presentCardGlintFace} from './printing-choices.mjs';
import {localAssetFetcher} from './asset-urls.mjs';
let library;
export const cardGlintAsset = name => new URL(`./card-glint/${__CARD_GLINT_REVISION__}/${name}`, document.baseURI);
export function loadCardGlint() {
  if (!library) library = (async () => {
    const base = cardGlintAsset('');
    const version = typeof __CARD_GLINT_ASSETS__ === 'string' && __CARD_GLINT_ASSETS__;
    const stylesheet = new Promise((resolve, reject) => {
      const link = document.createElement('link');
      link.rel = 'stylesheet'; link.href = new URL(version ? 'local.css?v='+version : 'magic.css', base).href;
      link.onload = resolve; link.onerror = () => {link.remove(); reject(new Error('card-glint fonts stylesheet failed'));};
      document.head.append(link);
    });
    const [api,files] = await Promise.all([
      import(/* @vite-ignore */ new URL('magic-presentation.js', base).href),
      version && fetch(new URL('local.json?v='+version, base), {cache:'force-cache'}).then(response=>{
        if (!response.ok) throw Error('CardGlint asset index unavailable');
        return response.json();
      }),
      stylesheet,
    ]);
    if (files) api.setAssetFetcher(localAssetFetcher(base,files));
    return api;
  })().catch(error => {library = undefined; throw error;});
  return library;
}

let images;
// Prewarm decoded layers in the same cache used by the painter. A printing
// alone cannot safely predict the live rules, stats or actions on a canvas.
export async function warmCardGlintImage(api, url) {
  images ??= new CardGlintImageCache(api.loadCanvasImages);
  const lease = await images.acquire(url);
  lease.release();
  return lease.images.size > 0;
}

// CardGlint owns the derived bitmaps and may close them on eviction. Keep
// only weak references and borrow them for the synchronous transition paint.
function rememberPreparedImages(prepared) {
  const refs = Array.from(prepared, ([key,image]) => [key,new WeakRef(image)]);
  const metadata = {...prepared};
  return () => {
    const live = Object.assign(new Map(), metadata);
    for (const [key,ref] of refs) {
      const image = ref.deref();
      if (!image?.width || !image.height) return null;
      live.set(key,image);
    }
    return live;
  };
}

const queue = new CardGlintRenderQueue(async (face,{throwIfObsolete}) => {
  const api = await loadCardGlint();
  throwIfObsolete();
  images ??= new CardGlintImageCache(api.loadCanvasImages);
  // Interactions are measured on the face that was actually painted.
  const presented = presentCardGlintFace(api, face);
  let preparedImages, largeLandSymbol;
  const canvas = await api.composeCardTexture({face:presented,printingId:null,printedImage:null}, 'inspect', new AbortController().signal,
    {
      loadImages:(urls,signal)=>images.images(urls,signal),
      // Nonland printings can have generated layers too (e.g. the Eighth
      // Edition border). The transition needs the same layers as the face.
      onPreparedImages:(layers,largeSymbol)=>{
        preparedImages=rememberPreparedImages(layers);
        largeLandSymbol=largeSymbol;
      },
    });
  return {canvas,face:presented,api,preparedImages,largeLandSymbol};
});
export const renderCardGlint = (face,options) => queue.render(face,options);
export const hasCardGlintFrame = face => queue.has(face);

export const peekCardGlintFrame = face => queue.peek(face);
export const peekCardGlintImages = ({api,face,preparedImages}) => preparedImages
  ? preparedImages() : images?.peekImages(api.canvasAssetUrls(face));

// Keep the same frame geometry and artwork, omitting only the rules ink so
// the inspector can supply readable, scrollable live ability controls.
const rulesBackdrops = new WeakMap();
export function renderCardGlintRulesBackdrop(result) {
  if (result.rulesOmitted) return Promise.resolve(result.canvas);
  if (!rulesBackdrops.has(result)) {
    const {api,face}=result;
    const pending=api.composeCardTexture({face,printingId:null,printedImage:null,rulesText:false},'inspect',new AbortController().signal,
      {loadImages:(urls,signal)=>images.images(urls,signal)});
    rulesBackdrops.set(result,pending);
    pending.catch(()=>rulesBackdrops.delete(result));
  }
  return rulesBackdrops.get(result);
}

export async function renderCardGlintWithoutRules(face) {
  const api=await loadCardGlint();
  images ??= new CardGlintImageCache(api.loadCanvasImages);
  const presented=presentCardGlintFace(api,face);
  const result={api,face:presented};
  const canvas=await renderCardGlintRulesBackdrop(result);
  return {...result,canvas,rulesOmitted:true};
}
