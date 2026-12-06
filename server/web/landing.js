(()=>{
const L=document.getElementById('landing'); if(!L) return;
const R=document.documentElement, rm=matchMedia('(prefers-reduced-motion: reduce)').matches;
if(rm) R.classList.add('rm');

/* ---- i18n (Quelltexte sind Deutsch) ---- */
const EN={'nav.features':'Features','nav.together':'Play together','nav.download':'Download','nav.signin':'Sign in','nav.account':'Account & admin',
'hero.title':'Install. Play. Together.','hero.lead':'The Warule Game Launcher brings games by friends, for friends to your PC – with cloud saves, friends list, screenshot gallery and direct multiplayer.',
'cta.download':'Download the launcher','cta.more':'Learn more','fact.os':'Windows & Linux','fact.cloud':'Cloud saves','fact.oss':'Open source · GPL-3.0',
'games.title':'Games as different as your friends.','games.note':'Sample titles for illustration – these games are fictional.',
'g.zoomies':'Kart racer','g.pippin':'Farming & village life','g.hollowmere':'Action RPG','g.cogwork':'Factory builder','g.pennypeak':'Idle tycoon',
's1.title':'Your library. Tidy.','s1.text':'All installed games in one table: cover, last played, playtime and size. One click and you are on the game page.',
'lib.name':'Name','lib.last':'Last played','lib.time':'Playtime','lib.ago1':'2 hours ago','lib.ago2':'yesterday','lib.ago3':'3 days ago','lib.ago4':'last week','lib.never':'Never','demo':'Sample data with fictional games','demo2':'Sample data',
's2.title':'Your save travels with you.','s2.text':'Cloud saves fetch the latest state before launch and back it up after you quit – automatically, on every PC.','cloud.a':'PC A','cloud.b':'PC B','cloud.save':'Backed up',
's3.title':'See what your friends play.','s3.text':'Online status, chat and an activity feed per game: who played for the first time, who took a screenshot.',
'fr.playing':'playing Hollowmere','fr.online':'online','fr.off':'offline','feed.shot':'took a screenshot','feed.first':'played the game for the first time','feed.hours':'played for 50 hours',
's4.title':'Screenshots. Shared, not lost.','s4.text':'Press F12 in game – or pick them up from the game\'s screenshot folder. Full resolution stays local; friends get a slim 1080p version.',
'tg.title':'Connect directly. No port forwarding.','tg.text':'The launcher builds a private, encrypted WireGuard tunnel to your friends – entirely inside the launcher, without system drivers or admin rights. Only friends can see each other.',
'more.title':'And also.','m1.t':'Linux with Proton','m1.p':'Windows games run on Linux through a built-in runner manager (GE-Proton, CachyOS).','m2.t':'Portable','m2.p':'As a ZIP without installation – all data stays next to the app.',
'm3.t':'Discord status','m3.p':'Show your friends on Discord what you are playing. Can be switched off.','m4.t':'German & English','m4.p':'Interface and messages follow your system language.','m5.t':'Open source','m5.p':'GPL-3.0. Your own server, your own games, your own rules.',
'dl.title':'Ready? Get the launcher.','dl.lead':'You will find all versions on the GitHub release page. Sign in with username and password; new accounts need an invitation code.',
'dl.win':'Installer or portable ZIP','dl.lin':'AppImage or tar.gz','dl.btn':'Go to releases'};
const en=!/^de/i.test((navigator.languages&&navigator.languages[0])||navigator.language||'de');
if(en){R.lang='en';document.title='Warule – Game Launcher';
 L.querySelectorAll('[data-i18n]').forEach(e=>{const v=EN[e.dataset.i18n];if(v)e.textContent=v});}
else R.lang='de';

/* ---- Release-Link vom Server ---- */
fetch('/api/site').then(r=>r.ok?r.json():null).then(j=>{if(j&&j.releases_url)L.querySelectorAll('[data-releases]').forEach(a=>a.href=j.releases_url)}).catch(()=>{});
/* ---- Betriebssystem hervorheben ---- */
const ua=navigator.userAgent;const os=/Windows/i.test(ua)?'windows':/Linux|X11/i.test(ua)&&!/Android/i.test(ua)?'linux':'';
if(os){const c=L.querySelector(`[data-os="${os}"]`);c&&c.classList.add('is-you')}

/* ---- Hero-Titel wortweise ---- */
const h1=L.querySelector('[data-split]');
if(h1){const words=h1.textContent.trim().split(/\s+/);h1.setAttribute('aria-label',h1.textContent.trim());h1.textContent='';
 words.forEach(w=>{const o=document.createElement('span');o.className='w';o.setAttribute('aria-hidden','true');const s=document.createElement('span');s.textContent=w;o.append(s);h1.append(o,' ')});
 h1.querySelectorAll('.w>span').forEach((s,i)=>s.style.setProperty('--i',i));}
requestAnimationFrame(()=>requestAnimationFrame(()=>L.classList.add('is-ready')));

/* ---- Reveal ---- */
const io=new IntersectionObserver(es=>es.forEach(e=>{if(e.isIntersecting){e.target.classList.add('in');io.unobserve(e.target)}}),{threshold:.15,rootMargin:'0px 0px -8% 0px'});
L.querySelectorAll('[data-reveal],[data-path]').forEach(e=>io.observe(e));
L.querySelectorAll('[data-stagger]').forEach(g=>[...g.children].forEach((c,i)=>c.style.setProperty('--d',i*.1+'s')));
L.querySelectorAll('.lib__row:not(.lib__row--head)').forEach((r,i)=>r.style.setProperty('--k',i));

/* ---- Scroll-getriebene Animation (ein rAF-Loop) ---- */
const top=L.querySelector('.top'), bar=L.querySelector('.progress'),
  fans=[...L.querySelectorAll('.fan')], marq=[...L.querySelectorAll('[data-marquee]')],
  story=L.querySelector('[data-story]'), steps=[...L.querySelectorAll('.step')], dots=[...L.querySelectorAll('.story__dots li')];
fans.forEach(f=>f.style.setProperty('--s',(parseFloat(f.dataset.speed)*800)+'px'));
let cur=-1,ticking=false;
function setStep(i){ if(i===cur)return;cur=i;steps.forEach((s,k)=>{s.classList.toggle('is-on',k===i);s.classList.toggle('is-past',k<i);s.setAttribute('aria-hidden',k===i?'false':'true')});dots.forEach((d,k)=>d.classList.toggle('on',k===i))}
function frame(){
  ticking=false;
  const y=scrollY,vh=innerHeight,max=document.documentElement.scrollHeight-vh;
  bar.style.setProperty('--p',max>0?y/max:0);
  top.classList.toggle('is-stuck',y>40);
  if(!rm){
    const sy=Math.min(y/vh,1.4); fans.forEach(f=>f.style.setProperty('--sy',sy));
    marq.forEach(m=>{const r=m.getBoundingClientRect();if(r.bottom<-50||r.top>vh+50)return;const t=m.querySelector('.marquee__track');
      const span=t.scrollWidth-m.clientWidth;const p=(vh-r.top)/(vh+r.height);const dir=+m.dataset.marquee;
      t.style.setProperty('--mx',(dir<0?-p*span:-(1-p)*span)+'px')});
    if(story){const r=story.getBoundingClientRect();const total=story.offsetHeight-vh;const p=Math.min(Math.max(-r.top/total,0),.9999);setStep(Math.floor(p*steps.length));}
  } else steps.forEach(s=>s.classList.add('is-on'));
}
const req=()=>{if(!ticking){ticking=true;requestAnimationFrame(frame)}};
addEventListener('scroll',req,{passive:true});addEventListener('resize',req);frame();
addEventListener('hashchange',()=>{if(location.hash==='#login')location.reload()});
})();
