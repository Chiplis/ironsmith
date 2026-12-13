// Foreground work jumps ahead of queued warming. One slot stays available for
// it while a background card waits on network assets. Painting stays on the UI
// thread; concurrency overlaps asset loading, not Canvas2D drawing.
export class CardGlintRenderQueue {
  constructor(paint, {concurrency=2, maxBytes=96*1024*1024}={}) {
    Object.assign(this,{paint,concurrency,maxBytes});
    this.entries=new Map(); this.pending=[]; this.running=0; this.backgroundRunning=0; this.bytes=0;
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
  peek(face){return this.entries.get(this.key(face))?.result;}
  has(face){return this.entries.has(this.key(face));}
  render(face,{background=false,signal}={}){
    const key=this.key(face), existing=this.entries.get(key);
    if(existing){
      existing.consumers?.add(signal);
      this.entries.delete(key); this.entries.set(key,existing);
      if(!background && existing.background){existing.background=false; this.pump();}
      return existing.promise;
    }
    const entry={key,face,background,bytes:0,consumers:new Set([signal])};
    entry.promise=new Promise((resolve,reject)=>Object.assign(entry,{resolve,reject}));
    this.entries.set(key,entry); this.pending.push(entry);
    this.pump(); return entry.promise;
  }
  pump(){
    while(this.running<this.concurrency){
      let index=this.pending.findIndex(entry=>!entry.background);
      if(index<0 && !this.backgroundRunning) index=this.pending.length?0:-1;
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
        this.bytes+=entry.bytes; entry.complete=true; entry.result=result; this.trim(); entry.resolve(result);
      },error=>{this.entries.delete(entry.key); entry.reject(error);}).finally(()=>{
        entry.consumers=null;
        this.running--; if(wasBackground)this.backgroundRunning--; this.pump();
      });
    }
  }
  trim(){
    for(const [key,entry] of this.entries){
      if(this.bytes<=this.maxBytes)break;
      // Never evict an in-flight promise: mounts must join background work.
      if(!entry.complete)continue;
      this.entries.delete(key); this.bytes-=entry.bytes;
    }
  }
}
