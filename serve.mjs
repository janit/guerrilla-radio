// node serve.mjs [port] [host]
// Serves this folder for trying the page: on this computer only unless a host such as 0.0.0.0 is given. The page
// needs a secure context for the microphone and for its encryption: http://127.0.0.1 counts as one, a LAN address
// does not (use https there).
import http from 'node:http'
import fs from 'node:fs'
import path from 'node:path'
import {fileURLToPath} from 'node:url'

const root=path.dirname(fileURLToPath(import.meta.url)),port=+process.argv[2]||8000,host=process.argv[3]||'127.0.0.1'
const types={'.html':'text/html; charset=utf-8','.js':'text/javascript','.mjs':'text/javascript','.wasm':'application/wasm','.json':'application/json','.webmanifest':'application/manifest+json','.png':'image/png','.jpg':'image/jpeg','.svg':'image/svg+xml','.md':'text/plain; charset=utf-8'}

http.createServer((req,res)=>{
 let file=path.normalize(decodeURIComponent(new URL(req.url,'http://x').pathname))
 if(file.endsWith('/'))file+='index.html'
 const full=path.join(root,file)
 if(!full.startsWith(root+path.sep)){res.writeHead(403);return res.end()}
 fs.readFile(full,(err,data)=>{
  if(err){res.writeHead(404,{'content-type':'text/plain'});return res.end('not found')}
  res.writeHead(200,{'content-type':types[path.extname(full)]||'application/octet-stream','cache-control':'no-cache'})
  res.end(data)
 })
}).listen(port,host,()=>console.log(`serving ${root} at http://${host}:${port}/`))
