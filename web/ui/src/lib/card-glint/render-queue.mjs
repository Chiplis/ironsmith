// Foreground work jumps ahead of queued warming. One slot stays available for
// it while a background card waits on network assets. Painting stays on the UI
// thread; concurrency overlaps asset loading, not Canvas2D drawing.
export class CardGlintRenderQueue {
  constructor(paint, {concurrency=2, maxBytes=96*1024*1024}={}) {
    Object.assign(this,{paint,concurrency,maxBytes});
    this.entries=new Map(); this.pending=[]; this.running=0; this.backgroundRunning=0; this.bytes=0;
    this.frameBytes=0;
  }
  key(face){
    // CardGlint only changes the indicator when current colors differ from
    // the printed set. Keep every actual override, including colorless [].
    const {colors,currentColors}=face;
    if (Array.isArray(colors) && Array.isArray(currentColors)
        && colors.length===currentColors.length && colors.every(color=>currentColors.includes(color))) {
      return JSON.stringify({...face,currentColors:undefined});
    }
    return JSON.stringify(face);
  }
  peek(face){
    const entry=this.entries.get(this.key(face));
    if(entry?.result)entry.speculative=false;
    return entry?.result;
  }
  has(face){return this.entries.has(this.key(face));}
  render(face,{background=false,speculative=false,signal}={}){
    const key=this.key(face), existing=this.entries.get(key);
    if(existing){
      existing.consumers?.add(signal);
      if(!speculative)existing.speculative=false;
      this.entries.delete(key); this.entries.set(key,existing);
      if(!background && existing.background){existing.background=false; this.pump();}
      return existing.promise;
    }
    // Do not spend the whole match rendering and then evicting a large deck.
    // A dealt card can still promote a pending render or request it normally.
    if(speculative && this.bytes+this.frameBytes>this.maxBytes)return Promise.resolve(null);
    const entry={key,face,background,speculative,bytes:0,consumers:new Set([signal])};
    entry.promise=new Promise((resolve,reject)=>Object.assign(entry,{resolve,reject}));
    this.entries.set(key,entry); this.pending.push(entry);
    this.pump(); return entry.promise;
  }
  pump(){
    while(this.running<this.concurrency){
      let index=this.pending.findIndex(entry=>!entry.background);
      if(index<0 && !this.backgroundRunning && this.pending.length){
        index=this.pending.findIndex(entry=>!entry.speculative);
        if(index<0)index=0;
      }
      if(index<0)return;
      const [entry]=this.pending.splice(index,1), wasBackground=entry.background;
      this.running++; if(wasBackground)this.backgroundRunning++;
      // A shared render remains useful while any consumer still wants it.
      // Check again after library loading, before costly composition begins.
      const throwIfObsolete=()=>{
        if([...entry.consumers].every(signal=>signal?.aborted))
          throw new DOMException('Card frame superseded','AbortError');
      };
      Promise.resolve().then(()=>{
        throwIfObsolete();
        return this.paint(entry.face,{throwIfObsolete});
      }).then(result=>{
        entry.bytes=result.canvas.width*result.canvas.height*4;
        this.frameBytes=entry.bytes;
        this.bytes+=entry.bytes; entry.complete=true; entry.result=result; this.trim(); entry.resolve(result);
      },error=>{this.entries.delete(entry.key); entry.reject(error);}).finally(()=>{
        entry.consumers=null;
        this.running--; if(wasBackground)this.backgroundRunning--; this.pump();
      });
    }
  }
  trim(){
    // Reclaim undealt deck canvases before frames used at the table.
    for(const speculative of [true,false]){
      for(const [key,entry] of this.entries){
        if(this.bytes<=this.maxBytes)return;
        if(!entry.complete || entry.speculative!==speculative)continue;
        this.entries.delete(key); this.bytes-=entry.bytes;
      }
    }
  }
}
