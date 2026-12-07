// Warule Web: OAuth-Login (für den Launcher) + Admin-Bereich. Single-Page, alles per fetch.
// ---- Sprache: Englisch ist Standard, Deutsch bei deutscher Browser-/Systemsprache ----
const DE=(navigator.languages&&navigator.languages[0]||navigator.language||'en').toLowerCase().startsWith('de');
const EN={
'Registrieren':'Register','Anmelden':'Sign in','Benutzername':'Username','Passwort':'Password',
'Einladungscode (nicht beim ersten Benutzer)':'Invitation code (not needed for the first user)','Konto anlegen':'Create account','Zum Login':'Back to sign in',
'Angemeldet – du kannst zum Launcher zurückkehren.':'Signed in – you can return to the launcher.',
'Angemeldet. Nutze den Launcher, um Spiele zu installieren. Admin-Funktionen sind nur für Administratoren.':'Signed in. Use the launcher to install games. Admin features are for administrators only.',
'Abmelden':'Sign out','Spiele':'Games','Benutzer':'Users','Einladungen':'Invitations','Einladungscodes':'Invitation codes','Neuer Code':'New code','Code':'Code','Status':'Status',
'offen':'open','Löschen':'Delete','Name':'Name','Rolle':'Role','Admin':'Admin','User':'User','gesperrt':'disabled','aktiv':'active','Admin entziehen':'Revoke admin','Zum Admin':'Make admin',
'Entsperren':'Enable','Sperren':'Disable','Neues Passwort (min. 8 Zeichen)':'New password (min. 8 characters)','Benutzer löschen?':'Delete user?',
'Spiele & DLCs':'Games & DLCs','Typ':'Type','Plattformen':'Platforms','Bearbeiten':'Edit','Spiel':'Game','Spiel (und DLCs) löschen?':'Delete game (and its DLCs)?',
'Spiel hochladen / aktualisieren':'Upload / update game','GameID (a-z, 0-9, . _ -)':'Game ID (a-z, 0-9, . _ -)','Hauptspiel':'Main game','DLC':'DLC',
'Abhängigkeit (GameID des Hauptspiels, nur DLC)':'Dependency (game ID of the main game, DLC only)','Version':'Version','Unterordner (DLC)':'Subfolder (DLC)',
'Savegame-Pfad (relativ zum Spielordner)':'Savegame path (relative to the game folder)','Start-Datei Windows':'Windows executable','Start-Datei Linux':'Linux executable',
'Beschreibung':'Description','Hintergrundbild':'Background image','Icon (quadratisch 1:1, z.B. für Discord; leer = Cover)':'Icon (square 1:1, e.g. for Discord; empty = cover)','Trailer (mp4/webm)':'Trailer (mp4/webm)','Vorschaubilder (mehrere, ersetzt bestehende)':'Screenshots (multiple, replaces existing)',
'ZIP Windows (Upload)':'Windows ZIP (upload)','ZIP Linux (Upload)':'Linux ZIP (upload)','Oder externe ZIP-URL (z.B. S3/Mega)':'Or external ZIP URL (e.g. S3/Mega)',
'Direkter http(s)-Link, der Range-Requests unterstützt. Ein Upload ersetzt die URL und umgekehrt. SHA-256 und Größe sind optional (ohne SHA-256 wird der Download nicht geprüft).':'Direct http(s) link supporting range requests. An upload replaces the URL and vice versa. SHA-256 and size are optional (without SHA-256 the download is not verified).',
'ZIP-URL Windows':'Windows ZIP URL','ZIP-URL Linux':'Linux ZIP URL','SHA-256 Windows (optional)':'Windows SHA-256 (optional)','SHA-256 Linux (optional)':'Linux SHA-256 (optional)',
'Größe Windows in Bytes (optional)':'Windows size in bytes (optional)','Größe Linux in Bytes (optional)':'Linux size in bytes (optional)',
'Speichern':'Save','Gespeichert.':'Saved.','Netzwerkfehler':'Network error','Zurück':'Back'
};
const PAT=[[/^benutzt von (.*)$/,'used by $1'],[/^DLC \((.*)\)$/,'DLC ($1)'],[/^Angemeldet als (.*)\.$/,'Signed in as $1.']];
const t=s=>{if(DE)return s;if(EN[s])return EN[s];for(const[r,o]of PAT)if(r.test(s))return s.replace(r,o);return s};
function translate(root){
  if(DE)return;
  const w=document.createTreeWalker(root,NodeFilter.SHOW_TEXT);let n;
  while((n=w.nextNode())){const v=n.nodeValue,k=v.trim();if(k){const e=t(k);if(e!==k)n.nodeValue=v.replace(k,e)}}
}
document.documentElement.lang=DE?'de':'en';
const $=(s,r=document)=>r.querySelector(s);
const esc=s=>String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const app=$('#app');
if(!DE)new MutationObserver(()=>translate(app)).observe(app,{childList:true,subtree:true,characterData:false});
const q=new URLSearchParams(location.search);
let tok=sessionStorage.getItem('wtok');

async function api(path,opt={}){
  const h={...(opt.headers||{})};
  if(tok)h.Authorization='Bearer '+tok;
  if(opt.json){h['Content-Type']='application/json';opt.body=JSON.stringify(opt.json)}
  const r=await fetch(path,{...opt,headers:h});
  const d=await r.json().catch(()=>({}));
  if(!r.ok)throw new Error(d.error||r.statusText);
  return d;
}
const logo='<div class="logo">WARU<b>LE</b></div>';

function loginView(mode){
  const oauth=q.get('client_id')&&q.get('redirect_uri');
  const reg=mode==='register';
  app.innerHTML=`<div class="center"><form class="card login" id="f">${logo}
    <h2 style="margin-top:.8rem">${reg?'Registrieren':'Anmelden'}</h2>
    <label>Benutzername</label><input name="u" autocomplete="username" required>
    <label>Passwort</label><input name="p" type="password" autocomplete="${reg?'new-password':'current-password'}" required>
    ${reg?'<label>Einladungscode (nicht beim ersten Benutzer)</label><input name="i" autocomplete="off">':''}
    <div class="row" style="margin-top:1rem"><button class="grow">${reg?'Konto anlegen':'Anmelden'}</button>
    <button type="button" class="ghost" id="sw">${reg?'Zum Login':'Registrieren'}</button></div>
    <div class="msg" id="m"></div></form></div>`;
  $('#sw').onclick=()=>loginView(reg?'login':'register');
  $('#f').onsubmit=async e=>{
    e.preventDefault();const m=$('#m');m.className='msg';m.textContent='';
    const f=new FormData(e.target),u=f.get('u'),p=f.get('p');
    try{
      if(reg){await api('/api/register',{method:'POST',json:{username:u,password:p,invite:f.get('i')||null}});}
      if(oauth){
        const d=await api('/oauth/authorize',{method:'POST',json:{username:u,password:p,client_id:q.get('client_id'),redirect_uri:q.get('redirect_uri'),code_challenge:q.get('code_challenge')||''}});
        m.className='msg ok';m.textContent=t('Angemeldet – du kannst zum Launcher zurückkehren.');
        location.href=d.redirect;
      }else{
        const d=await api('/api/login',{method:'POST',json:{username:u,password:p}});
        tok=d.access_token;sessionStorage.setItem('wtok',tok);
        d.is_admin?adminView():info(t('Angemeldet. Nutze den Launcher, um Spiele zu installieren. Admin-Funktionen sind nur für Administratoren.'));
      }
    }catch(x){m.className='msg err';m.textContent=x.message}
  };
}
function info(txt){app.innerHTML=`<div class="center"><div class="card login">${logo}<p>${esc(txt)}</p><button id="lo" class="ghost">Abmelden</button></div></div>`;$('#lo').onclick=logout}
function logout(){if(tok)fetch('/oauth/revoke',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({token:tok})});sessionStorage.removeItem('wtok');tok=null;loginView('login')}

function adminView(tab='games'){
  app.innerHTML=`<div class="wrap"><div class="row">${logo}<span class="grow"></span><button class="ghost sm" id="lo">Abmelden</button></div>
  <div class="tabs">${['games:Spiele','users:Benutzer','invites:Einladungen'].map(t=>{const[k,l]=t.split(':');return`<button data-t="${k}" class="${k===tab?'on':''}">${l}</button>`}).join('')}</div>
  <div id="c"></div></div>`;
  $('#lo').onclick=logout;
  app.querySelectorAll('.tabs button').forEach(b=>b.onclick=()=>adminView(b.dataset.t));
  ({games:gamesTab,users:usersTab,invites:invitesTab})[tab]();
}
const fail=x=>{if(/unauthorized/.test(x.message)){logout()}else alert(x.message)};

async function invitesTab(){
  const c=$('#c');
  const load=async()=>{
    const l=await api('/api/admin/invites');
    c.innerHTML=`<div class="card"><div class="row"><h3 class="grow">Einladungscodes</h3><button id="n">Neuer Code</button></div>
    <table><tr><th>Code</th><th>Status</th><th></th></tr>${l.map(i=>`<tr><td><code>${esc(i.code)}</code></td><td>${i.used_by?'benutzt von '+esc(i.used_by):'offen'}</td><td>${i.used_by?'':`<button class="sm danger" data-d="${esc(i.code)}">Löschen</button>`}</td></tr>`).join('')}</table></div>`;
    $('#n').onclick=async()=>{await api('/api/admin/invites',{method:'POST'}).catch(fail);load()};
    c.querySelectorAll('[data-d]').forEach(b=>b.onclick=async()=>{await api('/api/admin/invites/'+b.dataset.d,{method:'DELETE'}).catch(fail);load()});
  };load().catch(fail);
}
async function usersTab(){
  const c=$('#c');
  const load=async()=>{
    const l=await api('/api/admin/users');
    c.innerHTML=`<div class="card"><h3>Benutzer</h3><table><tr><th>Name</th><th>Rolle</th><th>Status</th><th></th></tr>${l.map(u=>`<tr><td>${esc(u.username)}</td><td>${u.is_admin?'Admin':'User'}</td><td>${u.disabled?'gesperrt':'aktiv'}</td>
    <td class="row"><button class="sm ghost" data-a="${u.id}" data-v="${!u.is_admin}">${u.is_admin?'Admin entziehen':'Zum Admin'}</button>
    <button class="sm ghost" data-s="${u.id}" data-v="${!u.disabled}">${u.disabled?'Entsperren':'Sperren'}</button>
    <button class="sm ghost" data-p="${u.id}">Passwort</button><button class="sm danger" data-x="${u.id}">Löschen</button></td></tr>`).join('')}</table></div>`;
    const patch=(id,j)=>api('/api/admin/users/'+id,{method:'POST',json:j}).then(load).catch(fail);
    c.querySelectorAll('[data-a]').forEach(b=>b.onclick=()=>patch(b.dataset.a,{is_admin:b.dataset.v==='true'}));
    c.querySelectorAll('[data-s]').forEach(b=>b.onclick=()=>patch(b.dataset.s,{disabled:b.dataset.v==='true'}));
    c.querySelectorAll('[data-p]').forEach(b=>b.onclick=()=>{const p=prompt(t('Neues Passwort (min. 8 Zeichen)'));if(p)patch(b.dataset.p,{password:p})});
    c.querySelectorAll('[data-x]').forEach(b=>b.onclick=()=>{if(confirm(t('Benutzer löschen?')))api('/api/admin/users/'+b.dataset.x,{method:'DELETE'}).then(load).catch(fail)});
  };load().catch(fail);
}
async function gamesTab(){
  const c=$('#c');
  const load=async()=>{
    const l=await api('/api/games');
    c.innerHTML=`<div class="card"><div class="row"><h3 class="grow">Spiele & DLCs</h3></div>
    <table><tr><th>ID</th><th>Name</th><th>Typ</th><th>Plattformen</th><th></th></tr>${l.map(g=>`<tr><td><code>${esc(g.id)}</code></td><td>${esc(g.name)}</td><td>${g.kind==='dlc'?'DLC ('+esc(g.dependency)+')':'Spiel'}</td><td>${g.windows?'Win ':''}${g.linux?'Linux':''}</td>
    <td class="row"><button class="sm ghost" data-e="${esc(g.id)}">Bearbeiten</button><button class="sm danger" data-x="${esc(g.id)}">Löschen</button></td></tr>`).join('')}</table></div>
    <div class="card" style="margin-top:1rem"><h3 id="ft">Spiel hochladen / aktualisieren</h3><form id="gf">
    <div class="grid2"><div><label>GameID (a-z, 0-9, . _ -)</label><input name="id" required></div><div><label>Name</label><input name="name" required></div>
    <div><label>Typ</label><select name="kind"><option value="game">Hauptspiel</option><option value="dlc">DLC</option></select></div><div><label>Abhängigkeit (GameID des Hauptspiels, nur DLC)</label><input name="dependency"></div>
    <div><label>Version</label><input name="version" value="1.0"></div><div><label>Unterordner (DLC)</label><input name="install_subdir"></div>
    <div><label>Savegame-Pfad (relativ zum Spielordner)</label><input name="save_path"></div>
    <div><label>Netzwerk-Ports des Spiels (einer pro Zeile: 7777 = TCP+UDP, tcp:7777, udp:27015)</label><textarea name="net_ports" rows="3"></textarea></div>
    <div><label>Screenshot-Ordner (einer pro Zeile; Platzhalter %APPDATA% %LOCALAPPDATA% %DOCUMENTS% %USERPROFILE% %HOME% %GAMEDIR%)</label><textarea name="screenshot_paths" rows="3" placeholder="%DOCUMENTS%/MyGame/Screenshots&#10;~/.local/share/MyGame/screens"></textarea></div>
    <div><label>Start-Datei Windows</label><input name="exe_windows"></div><div><label>Start-Datei Linux</label><input name="exe_linux"></div></div>
    <label>Beschreibung</label><textarea name="description" rows="4"></textarea>
    <div class="grid2"><div><label>Hintergrundbild</label><input type="file" name="background" accept="image/*"></div><div><label>Trailer (mp4/webm)</label><input type="file" name="trailer" accept="video/mp4,video/webm"></div>
    <div><label>Vorschaubilder (mehrere, ersetzt bestehende)</label><input type="file" name="screenshots" accept="image/*" multiple></div><div><label>Icon (quadratisch 1:1, z.B. für Discord; leer = Cover)</label><input type="file" name="icon" accept="image/*"></div>
    <div><label>ZIP Windows (Upload)</label><input type="file" name="zip_windows" accept=".zip"></div><div><label>ZIP Linux (Upload)</label><input type="file" name="zip_linux" accept=".zip"></div></div>
    <h3 style="margin-top:1.2rem">Oder externe ZIP-URL (z.B. S3/Mega)</h3>
    <p class="msg" style="margin:.2rem 0 0;color:var(--dim)">Direkter http(s)-Link, der Range-Requests unterstützt. Ein Upload ersetzt die URL und umgekehrt. SHA-256 und Größe sind optional (ohne SHA-256 wird der Download nicht geprüft).</p>
    <div class="grid2"><div><label>ZIP-URL Windows</label><input name="url_zip_windows" type="url" placeholder="https://…"></div><div><label>ZIP-URL Linux</label><input name="url_zip_linux" type="url" placeholder="https://…"></div>
    <div><label>SHA-256 Windows (optional)</label><input name="sha256_windows" maxlength="64"></div><div><label>SHA-256 Linux (optional)</label><input name="sha256_linux" maxlength="64"></div>
    <div><label>Größe Windows in Bytes (optional)</label><input name="size_windows" inputmode="numeric"></div><div><label>Größe Linux in Bytes (optional)</label><input name="size_linux" inputmode="numeric"></div></div>
    <div class="row" style="margin-top:1rem"><button>Speichern</button></div><div class="bar"><i id="pb"></i></div><div class="msg" id="gm"></div></form></div>`;
    c.querySelectorAll('[data-x]').forEach(b=>b.onclick=()=>{if(confirm(t('Spiel (und DLCs) löschen?')))api('/api/admin/games/'+b.dataset.x,{method:'DELETE'}).then(load).catch(fail)});
    c.querySelectorAll('[data-e]').forEach(b=>b.onclick=()=>{
      const g=l.find(x=>x.id===b.dataset.e),f=$('#gf');
      for(const k of['id','name','kind','dependency','version','install_subdir','save_path','screenshot_paths','net_ports','exe_windows','exe_linux','description'])f.elements[k].value=k==='screenshot_paths'?(g[k]||[]).join('\n'):k==='net_ports'?(g[k]||[]).map(p=>p.proto+':'+p.port).join('\n'):(g[k]??'');
      f.scrollIntoView({behavior:'smooth'});
    });
    $('#gf').onsubmit=e=>{
      e.preventDefault();const fd=new FormData(e.target);
      for(const[k,v]of[...fd.entries()])if(v instanceof File&&v.size===0)fd.delete(k);
      const x=new XMLHttpRequest();x.open('POST','/api/admin/games');x.setRequestHeader('Authorization','Bearer '+tok);
      x.upload.onprogress=ev=>{if(ev.lengthComputable)$('#pb').style.width=(100*ev.loaded/ev.total)+'%'};
      x.onload=()=>{const m=$('#gm');let d={};try{d=JSON.parse(x.responseText)}catch{}
        if(x.status<300){m.className='msg ok';m.textContent=t('Gespeichert.');load()}else{m.className='msg err';m.textContent=d.error||x.statusText}};
      x.onerror=()=>{$('#gm').className='msg err';$('#gm').textContent=t('Netzwerkfehler')};
      x.send(fd);
    };
  };load().catch(fail);
}

(async()=>{
  const showApp=()=>{const l=document.getElementById('landing');if(l)l.remove();app.hidden=false;document.documentElement.classList.remove('lp');document.body.classList.remove('lp')};
  if(!q.get('client_id')&&!tok&&location.hash!=='#login'){return} // Startseite (landing.js)
  showApp();
  if(q.get('client_id')){return loginView('login')}
  if(tok){try{const me=await api('/api/me');return me.is_admin?adminView():info(t('Angemeldet als '+me.username+'.'))}catch{sessionStorage.removeItem('wtok');tok=null}}
  loginView('login');
})();
