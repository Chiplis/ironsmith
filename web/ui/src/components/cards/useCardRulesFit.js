import {useLayoutEffect,useRef} from 'react';

// The fallback and CardGlint's HTML controls both have fixed rules windows.
// Measure the actual wrapped lines (including buttons, symbols and flavor)
// before paint. Only extra abilities can opt into scrolling at the CSS size.
export default function useCardRulesFit(contentKey,{allowScroll=false,fitLabels=false}={}) {
  const rules=useRef(null);
  useLayoutEffect(()=>{
    const box=rules.current;
    box.scrollTop=0;
    let lastWidth=-1,lastHeight=-1;
    const fit=()=>{
      const width=box.clientWidth,height=box.clientHeight;
      if(!width||!height || (width===lastWidth && height===lastHeight))return;
      lastWidth=width;lastHeight=height;
      if(fitLabels) for(const label of box.parentElement.querySelectorAll('[data-fit-label]')){
        label.style.transform='';
        if(label.scrollWidth>label.clientWidth) label.style.transform=`scaleX(${label.clientWidth/label.scrollWidth})`;
      }
      box.style.removeProperty('font-size');
      const fits=()=>box.scrollHeight<=height && box.scrollWidth<=width;
      if(allowScroll || fits())return;
      let high=parseFloat(getComputedStyle(box).fontSize),low=Math.min(1,high);
      // A fixed pixel floor can still clip a legal printed card at small widths.
      while(high-low>.1){
        const size=(low+high)/2;
        box.style.fontSize=`${size}px`;
        if(fits())low=size;else high=size;
      }
      box.style.fontSize=`${low}px`;
    };
    const refit=()=>{lastWidth=-1;fit();};
    const observer=new ResizeObserver(fit);
    observer.observe(box);
    // Action availability can replace plain text with a button on the same card.
    const content=new MutationObserver(refit);
    content.observe(box,{childList:true,characterData:true,subtree:true});
    document.fonts.addEventListener('loadingdone',refit);
    fit();
    return()=>{
      observer.disconnect();
      content.disconnect();
      document.fonts.removeEventListener('loadingdone',refit);
    };
  },[contentKey,allowScroll,fitLabels]);
  return rules;
}
