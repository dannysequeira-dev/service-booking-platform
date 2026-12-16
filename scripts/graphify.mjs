#!/usr/bin/env node
// Local AST-only knowledge graph. Developer navigation aid, never app dependency.
import { spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { existsSync, lstatSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const bin = process.env.GRAPHIFY_BIN || 'graphify';
const cwd = process.cwd();
const git = (args) => {
  const r = spawnSync('git', args, {cwd, encoding:'utf8', maxBuffer: 8 * 1024 * 1024, shell:false});
  if (r.error || r.status !== 0) throw new Error('Git work tree required; initialize repository first.');
  return r.stdout;
};
const hex = (data) => createHash('sha256').update(data).digest('hex');
const top = path.resolve(git(['rev-parse','--show-toplevel']).trim());
if (top !== path.resolve(cwd)) throw new Error('Run from repository root.');
const base = path.join(top,'graphify-out');
const output = path.join(base,'appointment-code-graph');
const graphName = 'graph.json';
const metadataName = '.appointment-graph.json';
const sourceRoots = new Set(['apps','packages','scripts','tests','ops']);
const rootFiles = new Set(['package.json','pnpm-workspace.yaml','compose.yaml','compose.dev.yaml','compose.prod.yaml','.graphifyignore','.gitignore','.graphifyrc']);
const blockedDirs = new Set(['secrets','credentials','node_modules','.next','target','coverage','dist','build','backups','.artifacts','test-results','playwright-report','graphify-out']);
const blockedExt = /\.(pem|key|p12|pfx|crt|cer|jks|kdbx|env|dump|sqlite|db|log|jsonl|png|jpg|webp|pdf|docx|zip)$/i;

function sourceAllowed(rel) {
  const parts=rel.split('/');
  if (parts.length===1) return rootFiles.has(rel);
  return sourceRoots.has(parts[0]) && !parts.some(p=>blockedDirs.has(p.toLowerCase()) || /^\.env/i.test(p)) && !blockedExt.test(rel) && !/\.sql\.gz$/i.test(rel);
}
function fingerprint() {
  // Untracked, unignored changes are included; do not open ignored secrets.
  const files=[...new Set(git(['ls-files','-c','-o','--exclude-standard','-z']).split('\0').filter(Boolean))].filter(sourceAllowed).sort();
  for (const f of rootFiles) if (existsSync(path.join(top,f)) && !files.includes(f)) files.push(f);
  const h=createHash('sha256');
  for(const rel of files.sort()) {
    const file=path.join(top,rel);
    h.update(rel+'\0');
    if (!existsSync(file)) {h.update('missing\0'); continue;}
    const st=lstatSync(file);
    if (st.isSymbolicLink() || !st.isFile()) throw new Error('Unsupported symlink/nonfile in graph scope: '+rel);
    h.update(hex(readFileSync(file))+'\0');
  }
  return h.digest('hex');
}
function cleanEnv(out) {
  // Do not forward model/provider tokens or user-defined Graphify flags.
  const allowed = /^(path|pathext|systemroot|windir|comspec|home|userprofile|localappdata|appdata|homedrive|homepath|temp|tmp|tmpdir|lang|lc_all|pythonutf8)$/i;
  const env=Object.fromEntries(Object.entries(process.env).filter(([k])=>allowed.test(k)));
  return {...env,GRAPHIFY_OUT:path.relative(top,out).replaceAll('\\','/'),
    GRAPHIFY_BACKEND:'none',GRAPHIFY_QUERY_LOG_DISABLE:'1',GRAPHIFY_VIZ_NODE_LIMIT:'0',GRAPHIFY_NO_TIPS:'1'};
}
function run(args,out,quiet=false) {
  const r=spawnSync(bin,args,{cwd:top,env:cleanEnv(out),encoding:'utf8',shell:false,maxBuffer:4*1024*1024,timeout:300000});
  if(r.error || r.status!==0) {
    const tail=(r.stderr||r.stdout||'').slice(-1600);
    throw new Error('Graphify failed or unavailable: '+args[0]+'; '+(r.error?.message||'exit '+r.status)+'\n'+tail);
  }
  if(!quiet) {
    const lines=(r.stdout||'').split(/\r?\n/);
    const limited=lines.slice(0,80).join('\n').slice(0,9000);
    console.log(limited);
    if(lines.length>80 || (r.stdout||'').length>9000) console.log('[bounded excerpt; verify source]');
  }
  return (r.stdout||'').trim();
}
function version(out){return run(['--version'],out,true)}
function checkDerived(dir) {
  for(const name of ['memory','reflections','.graphify_learning.json']) if(existsSync(path.join(dir,name))) throw new Error('Unexpected derived content; refuse graph: '+name);
}
function safeDir(dir) {
  if(existsSync(dir) && (lstatSync(dir).isSymbolicLink() || !lstatSync(dir).isDirectory())) throw new Error('Unsafe graph directory: '+dir);
}
function readMeta() {
  safeDir(base); safeDir(output);
  if(!existsSync(path.join(output,graphName))||!existsSync(path.join(output,metadataName))) throw new Error('ABSENT: run refresh or use ordinary source search.');
  checkDerived(output);
  const g=path.join(output,graphName), m=path.join(output,metadataName);
  if(lstatSync(g).isSymbolicLink() || lstatSync(m).isSymbolicLink()) throw new Error('Unsafe graph metadata or symlink.');
  const data=JSON.parse(readFileSync(m,'utf8'));
  if(data.mode!=='code-only'||data.fingerprint!==fingerprint()||data.graphDigest!==hex(readFileSync(g))||data.version!==version(output)) throw new Error('STALE: run refresh or use ordinary source search.');
  return data;
}
function refresh(){
  safeDir(base); safeDir(output);
  mkdirSync(base,{recursive:true});
  const lock=path.join(base,'.refresh-lock');
  try{mkdirSync(lock)}catch{throw new Error('Refresh already running, or a stale lock; inspect manually.')}
  const stage=path.join(base,'.stage-'+randomUUID()), old=path.join(base,'.previous-'+randomUUID());
  try {
    const before=fingerprint(), v=version(stage);
    mkdirSync(stage);
    run(['extract','.','--code-only','--force'],stage);
    run(['cluster-only','.','--no-label','--no-viz'],stage);
    checkDerived(stage);
    const g=path.join(stage,graphName);
    if(!existsSync(g)||lstatSync(g).isSymbolicLink()) throw new Error('Missing regular graph output.');
    JSON.parse(readFileSync(g,'utf8'));
    run(['god-nodes','--top','1','--graph',g],stage,true);
    if(before!==fingerprint()) throw new Error('Sources changed during refresh; previous graph retained.');
    writeFileSync(path.join(stage,metadataName),JSON.stringify({mode:'code-only',fingerprint:before,graphDigest:hex(readFileSync(g)),version:v,createdAt:new Date().toISOString()},null,2));
    if(existsSync(output)) renameSync(output,old);
    try{renameSync(stage,output)}catch(err){if(existsSync(old))renameSync(old,output);throw err;}
    rmSync(old,{recursive:true,force:true});
    console.log('FRESH: local code-only graph refreshed.');
  } finally {
    rmSync(stage,{recursive:true,force:true});
    rmSync(lock,{recursive:true,force:true});
  }
}
const [command='status',...args]=process.argv.slice(2);
try {
  if(command==='status'&&!args.length){const m=readMeta();console.log('FRESH: '+m.createdAt+' ('+m.version+')');}
  else if(command==='refresh'&&!args.length)refresh();
  else {
    const count={query:1,explain:1,path:2,affected:1}[command];
    if(count!==args.length || !count || args.some(a=>a.startsWith('-')||a.length>400||!a.trim())) throw new Error('Usage: status|refresh|query "<question>"|explain "<node>"|path "<source>" "<target>"|affected "<node>"');
    readMeta();
    const bounds=command==='query'?['--budget','2000','--depth','2']:command==='affected'?['--depth','2']:[];
    run([command,...args,...bounds,'--graph',path.join(output,graphName)],output);
  }
} catch(e){console.error('graphify: '+e.message);process.exitCode=1;}
