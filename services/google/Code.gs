// Standalone Google Apps Script, V8. Deploy the web app as its owner.
// The address is resolved only on the server. Only doPost handles public data.
const tools = ['active', 'files', 'captures', 'homebrew', 'backups', 'studio', 'colors', 'link', 'releases'];
const systems = ['macOS', 'Linux'];
const kinds = {bug: 'Bug report', feature: 'Feature request', feedback: 'Feedback'};
const repo = 'appleforever11/orbit-switch';
function day_(ms) {
  return new Date(ms).toISOString().slice(0, 10);
}
function result_(ok) {
  return ContentService.createTextOutput(ok ? 'accepted' : 'rejected');
}
function fields_(v, names) {
  return v && typeof v === 'object' && !Array.isArray(v)
    && Object.keys(v).sort().join(',') === names
    && Object.values(v).every(x => typeof x === 'string');
}
function locked_(operation) {
  const lock = LockService.getScriptLock();
  if (!lock.tryLock(5000)) return false;
  try { return operation(PropertiesService.getScriptProperties()); }
  finally { lock.releaseLock(); }
}
function count_(v) {
  if (!fields_(v, 'metric,platform,type') || !tools.includes(v.metric)) return false;
  return locked_(db => {
    const key = 'usage-' + day_(Date.now());
    const totals = JSON.parse(db.getProperty(key) || '{}');
    const name = v.platform + '-' + v.metric;
    totals[name] = (totals[name] || 0) + 1;
    db.setProperty(key, JSON.stringify(totals));
    return true;
  });
}
function inbox_(subject, body) {
  const owner = Session.getEffectiveUser().getEmail();
  if (!owner) throw Error('No owner configured');
  MailApp.sendEmail({to: owner, subject: '[Orbit] ' + subject, body, name: 'Orbit'});
}
function report_(v) {
  if (!fields_(v, 'kind,log,message,platform,title,type,version')
      || !Object.prototype.hasOwnProperty.call(kinds, v.kind)
      || !/^\d{1,4}\.\d{1,4}\.\d{1,4}(?:-[A-Za-z0-9.-]{1,40})?$/.test(v.version)
      || !v.title.trim() || v.title.length > 200 || /[\u0000-\u001f\u007f]/.test(v.title)
      || !v.message.trim() || v.message.length > 6000 || v.log.length > 8192) return false;
  const reserved = locked_(db => {
    const key = 'mail-' + day_(Date.now());
    const n = Number(db.getProperty(key) || 0);
    if (n >= 60 || MailApp.getRemainingDailyQuota() < 5) return false;
    db.setProperty(key, String(n + 1));
    return true;
  });
  if (!reserved) return false;
  // No sender-supplied headers, HTML, URLs to fetch, or recipient fields.
  inbox_(kinds[v.kind] + ' · ' + v.platform, [
    v.title, 'Orbit ' + v.version + ' · ' + v.platform, '', v.message,
    v.log ? '\n--- User-approved diagnostics ---\n' + v.log : ''
  ].join('\n'));
  return true;
}
function doPost(e) {
  // No exceptions, email addresses, counters or submitted text in responses.
  try {
    if (!e || !e.postData || e.contentLength > 24000 || e.postData.contents.length > 24000
        || e.postData.type.split(';')[0] !== 'application/json') return result_(false);
    const v = JSON.parse(e.postData.contents);
    if (v && v.type === 'issue') return result_(issue_(v));
    if (v && systems.includes(v.platform)) {
      if (v.type === 'count') return result_(count_(v));
      if (v.type === 'report') return result_(report_(v));
    }
  } catch (_) { /* fail closed */ }
  return result_(false);
}
function doGet() { return result_(false); }

// Only an editor or private time trigger can run these functions.
function digest_(db, now) {
  const date = day_(now - 86400000);
  if (db.getProperty('sent') === date) return;
  const data = JSON.parse(db.getProperty('usage-' + date) || '{}');
  const report = systems.map(os => {
    const rows = tools.map(t => '  ' + t + '   ' + (data[os + '-' + t] || 0));
    return [os, ...rows].join('\n');
  });
  inbox_('Daily activity · ' + date + ' UTC', [
    'Opted-in installations active during the day, by platform and tool.',
    'Counts are approximate. Each installation counts once per day per tool.',
    ...report
  ].join('\n\n'));
  db.setProperty('sent', date);
  const cutoff = day_(now - 89 * 86400000);
  for (const k of db.getKeys()) {
    if (/^(usage|mail)-\d{4}-\d{2}-\d{2}$/.test(k) && k.slice(-10) < cutoff) db.deleteProperty(k);
  }
}
// Only the hash is public. The matching random value lives in a GitHub
// Actions secret. The issue event carries a number, never issue content.
const issueDigest = '5e54b8a0372212f379eba99f2deca3294c612682b8380557acbf65f75b42f1ab';
function issue_(v) {
  if (!fields_(v,'number,token,type') || !/^[1-9][0-9]{0,9}$/.test(v.number)
      || !/^[a-f0-9]{64}$/.test(v.token)) return false;
  const digest = Utilities.computeDigest(Utilities.DigestAlgorithm.SHA_256, v.token)
    .map(b => (b & 255).toString(16).padStart(2,'0')).join('');
  if (digest !== issueDigest) return false;
  return locked_(db => {
    const recent = JSON.parse(db.getProperty('recentIssues') || '[]');
    if (recent.includes(v.number)) return true;
    inbox_('New public GitHub issue #' + v.number, 'https://github.com/' + repo + '/issues/' + v.number);
    db.setProperty('recentIssues', JSON.stringify([...recent.slice(-99), v.number]));
    return true;
  });
}
function dailyOrbit() {
  digest_(PropertiesService.getScriptProperties(), Date.now());
}
function setUpOrbit() {
  const db = PropertiesService.getScriptProperties();
  if (!db.getProperty('sent')) db.setProperty('sent', day_(Date.now() - 86400000));
  if (!ScriptApp.getProjectTriggers().some(t => t.getHandlerFunction() === 'dailyOrbit')) {
    ScriptApp.newTrigger('dailyOrbit').timeBased().everyDays(1).atHour(2).inTimezone('Etc/UTC').create();
  }
}
