"""Local, self-contained failure index. No server or external dependencies."""
import json
import os
from pathlib import Path


def write_browser(out, rows, src):
    records, notes = [], {}
    for row in rows:
        for c in row["checks"]:
            if c["status"] not in ("failed", "unsupported", "missing", "fixture_error"):
                continue
            family = c["family"]
            if family not in notes:
                path = src / (("devoid" if family == "color" else family) + "_findings.md")
                if family == "complex_rulings":
                    path = src.parent / family / "README.md"
                notes[family] = Path(os.path.relpath(path, out)).as_posix() if path.exists() else ""
            kind = ("Source issue" if row.get("status") == "source_issue" else
                    "Non-gameplay" if row.get("status") == "non_gameplay" else
                    "Historical" if c.get("ruling_conflict") else
                    "Shared" if c["status"] == "failed" and c["scope"] == "shared" else
                    c["status"].capitalize())
            records.append([row["id"], row["card"], row["published_at"], row["comment"],
                            family, c["scenario"], kind, c.get("diagnostic", ""),
                            c.get("ruling_conflict", row.get("reason", ""))])
    payload = json.dumps([records, notes]).replace("<", r"\u003c")
    (out / "checks.html").write_text(_PAGE.replace("DATA_HERE", payload), encoding="utf-8")


_PAGE = """<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Ironsmith · Ruling checks</title>
<style>
body{margin:2rem auto;max-width:1080px;padding:0 4%;background:#f6f6f1;color:#1e3334;font:16px/1.5 system-ui}
h1{margin:0;font:600 2rem Georgia}h2{font-size:1.1rem;margin:0}a{color:#006356}
header,section{display:flex;gap:.6rem;flex-wrap:wrap;align-items:center}
header{position:sticky;top:0;background:#f6f6f1;padding:.8rem 0;border-bottom:2px solid #226459}
input,select,button{font:inherit;color:inherit;background:white;border:1px solid #96aaa7;border-radius:5px;padding:.35rem;max-width:100%}
input{flex:1 1 220px}button{cursor:pointer}button:disabled{opacity:.4}article{padding:1rem 0;border-bottom:1px solid #aebfba}
section{justify-content:space-between}p{margin:.55rem 0}small{color:#526a68}
pre{white-space:pre-wrap;overflow-wrap:anywhere;font-size:.88rem;background:#e8eeea;padding:.5rem}
b{font-size:.88rem;color:#863517}output{margin-right:auto}
</style>
<h1>Ironsmith ruling checks</h1>
<p>Each result is one check. Several checks can reflect one bug or fail on a setup step.
Shared checks exercise a mechanic with a controlled example. Historical checks conflict with newer text.
Follow the family notes for the review and compare them with the latest diagnostic below.</p>
<header><input id="q" type="search" aria-label="Search checks" placeholder="Card, row number, ruling or diagnostic">
<select id="family" aria-label="Family"><option value="">All families</option></select>
<select id="kind" aria-label="Outcome"><option value="">All outcomes</option></select>
<section style="width:100%"><output id="n"></output><button id="prev">Previous</button><button id="next">Next</button></section></header>
<main></main>
<script>
const [data,notes]=DATA_HERE;
const el=id=>document.getElementById(id), main=document.querySelector('main');
const size=40, searchable=data.map(r=>r.join(' ').toLowerCase());
let page=0;
function add(parent,tag,text){
 const child=document.createElement(tag);child.textContent=text;parent.append(child);return child
}
function show(){
 const query=el('q').value.toLowerCase().trim(), f=el('family').value,k=el('kind').value;
 const rows=data.filter((r,i)=>(!f||f===r[4])&&(!k||k===r[6])&&
   (/^\\d+$/.test(query)?String(r[0])===query:searchable[i].includes(query)));
 const start=page*size,end=Math.min(start+size,rows.length);
 el('n').textContent=rows.length?(start+1)+'–'+end+' of '+rows.length+' checks':'No matching checks';
 el('prev').disabled=!page;el('next').disabled=end>=rows.length;
 main.replaceChildren();
 for(const [id,name,date,text,family,scenario,kind,error,reason] of rows.slice(start,end)){
   const a=add(main,'article',''),head=add(a,'section','');
   add(head,'h2',name+' · #'+id);add(head,'b',kind);
   add(a,'small',date+' · '+family+' / '+scenario);add(a,'p',text);
   if(reason)add(a,'p',reason);if(error)add(a,'pre',error);
   if(notes[family])add(a,'a','Review notes for '+family).href=notes[family];
 }
 window.scrollTo(0,0)
}
for(const [key,i] of [['family',4],['kind',6]]){
 for(const value of [...new Set(data.map(r=>r[i]))].sort())add(el(key),'option',value)
}
for(const key of ['family','kind','q'])el(key).oninput=()=>{page=0;show()};
el('prev').onclick=()=>{page--;show()};el('next').onclick=()=>{page++;show()};show();
</script></html>"""
