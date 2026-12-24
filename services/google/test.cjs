const {test} = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const crypto = require('node:crypto');
const fixture = 'a'.repeat(64);
const code = require('node:fs').readFileSync(__dirname + '/Code.gs','utf8')
  .replace(/const issueDigest = '.*';/, "const issueDigest = '"+crypto.createHash('sha256').update(fixture).digest('hex')+"';");
function mock() {
  const data = new Map(), out = [], triggers = [];
  const db = {
    getProperty:k=>data.get(k), setProperty:(k,v)=>data.set(k,v),
    getKeys:()=>Array.from(data.keys()), deleteProperty:k=>data.delete(k)
  };
  const ctx = vm.createContext({
    ContentService: {createTextOutput:x=>x},
    PropertiesService:{getScriptProperties:()=>db},
    Session:{getEffectiveUser:()=>({getEmail:()=> 'owner@example.invalid'})},
    LockService:{getScriptLock:()=>({tryLock:()=>true, releaseLock(){}})},
    MailApp:{sendEmail:m=>out.push(m),getRemainingDailyQuota:()=>100},
    Utilities:{DigestAlgorithm:{SHA_256:'sha256'},computeDigest:(alg,input)=>Array.from(crypto.createHash(alg).update(input).digest())},
    ScriptApp:{getProjectTriggers:()=>triggers, newTrigger:name=>({
      timeBased(){return this}, everyDays(){return this}, atHour(){return this}, inTimezone(){return this}, create(){triggers.push({getHandlerFunction:()=>name})}
    })}
  });
  vm.runInContext(code,ctx);
  return {out,data,triggers,ctx,db,post:v=>ctx.doPost({postData:{contents:JSON.stringify(v),type:'application/json'}})};
}
const usage={type:'count',metric:'active',platform:'macOS'};
const ticket={type:'report',kind:'bug',version:'0.2.0',platform:'Linux',title:'Test',message:'example',log:''};
test('counts are closed, aggregate only, no public read API',()=>{
  const {post,data,out,ctx}=mock();
  for (const bad of [null,{}, { ...usage, user:'stray'}, {...usage,metric:'../../'}, {...usage,platform:'other'}]) assert.equal(post(bad),'rejected');
  assert.equal(post(usage),'accepted');
  assert.equal(post(usage),'accepted');
  assert.deepEqual([...data.values()],['{"macOS-active":2}']);
  assert.equal(out.length,0);
  assert.equal(ctx.doGet(),'rejected');
});
test('feedback is plaintext, owner-only and quota bounded',()=>{
  const {post,data,out}=mock();
  for (const bad of [{...ticket,to:'attacker'}, {...ticket,kind:'constructor'}, {...ticket,title:'a\nb'}, {...ticket,log:'x'.repeat(8300)}]) assert.equal(post(bad),'rejected');
  for (const kind of ['bug','feature','feedback']) assert.equal(post({...ticket,kind}),'accepted');
  assert.ok(out.every(m=>m.to==='owner@example.invalid'&&!m.htmlBody&&!m.cc));
  assert.deepEqual([...data.values()],['3']);
  for (let i=3;i<60;i++) assert.equal(post(ticket),'accepted');
  assert.equal(post(ticket),'rejected');
});
test('single private daily summary, bounded retention, public issue links only',()=>{
  const {ctx,db,data,out,post,triggers}=mock();
  ctx.setUpOrbit(); ctx.setUpOrbit();
  assert.equal(triggers.length,1);
  const event={type:'issue',number:'3',token:fixture};
  assert.equal(post({...event,token:'b'.repeat(64)}),'rejected');
  assert.equal(post({...event,number:'3/evil'}),'rejected');
  assert.equal(post(event),'accepted');
  assert.equal(post(event),'accepted');
  assert.equal(out.length,1);
  assert.equal(out[0].body,'https://github.com/appleforever11/orbit-switch/issues/3');
  data.set('usage-2001-01-01','{}');
  data.set('usage-2025-01-01','{"macOS-active":7}');
  for (let i=0;i<2;i++) ctx.digest_(db,Date.parse('2025-01-02'));
  assert.equal(out.length,2);
  assert.match(out[1].body,/active +7/);
  assert.equal(data.has('usage-2001-01-01'),false);
});
test('preview versions accepted, multiline versions rejected',()=>{
 const {post}=mock();
 assert.equal(post({...ticket,version:'0.3.1-dev.1'}),'accepted');
 assert.equal(post({...ticket,version:'0.3.1-dev.1\ninvalid'}),'rejected');
});
