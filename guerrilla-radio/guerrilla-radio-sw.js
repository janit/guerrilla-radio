// Keeps the Guerrilla Radio page and everything it needs (the shared code one folder up as well), so that it opens and listens without a network.
// The page is kept as both ./ and index.html, which are the same page. Served from the copy kept here first; each time the network is there the copy is brought up to date for the next start.
const CACHE='guerrilla-radio-32'
const FILES=['./','index.html','guerrilla-radio-qr.svg','../muzak.js','../pack.js','guerrilla-radio.muzak.wasm','guerrilla-radio-cover.jpg','guerrilla-radio.webmanifest','guerrilla-radio-icon-192.png','guerrilla-radio-icon-512.png']

self.addEventListener('install',e=>e.waitUntil(caches.open(CACHE).then(c=>c.addAll(FILES)).then(()=>self.skipWaiting())))
self.addEventListener('activate',e=>e.waitUntil(caches.keys().then(keys=>Promise.all(keys.filter(k=>k!==CACHE).map(k=>caches.delete(k)))).then(()=>self.clients.claim())))
self.addEventListener('fetch',e=>{
 const r=e.request
 if(r.method!=='GET'||new URL(r.url).origin!==location.origin)return
 e.respondWith(caches.open(CACHE).then(async c=>{
  const kept=await c.match(r,{ignoreSearch:true})
  const fresh=fetch(r).then(res=>{if(res.ok)c.put(r,res.clone());return res}).catch(()=>null)
  if(kept){e.waitUntil(fresh);return kept}
  return await fresh||(r.mode==='navigate'&&await c.match('index.html'))||Response.error()
 }))
})
