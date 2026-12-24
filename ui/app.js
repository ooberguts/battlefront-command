'use strict';
const $=id=>document.getElementById(id);
const icons={server:'M3 4h18v6H3zM3 14h18v6H3zM7 7h.5M7 17h.5',play:'M6 3l14 9-14 9z',box:'M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5M12 12v10',help:'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M9 9a3 3 0 1 1 4 3c-1 .5-1 1-1 2M12 17v.2',plus:'M5 12h14M12 5v14',x:'M6 6l12 12M6 18 18 6',up:'M6 15l6-6 6 6',down:'M6 9l6 6 6-6',mix:'M3 6h3c5 0 7 12 12 12h3m-3-3 3 3-3 3M3 18h3l3-3m6-6 3-3h3m-3-3 3 3-3 3',folder:'M3 5h6l2 2h10v13H3zM3 10h18',settings:'M3 7h4m4 0h10M3 17h10m4 0h4M7 5h4v4H7zM13 15h4v4h-4z',refresh:'M20 10a8 8 0 1 0-1 7M20 4v6h-6',stop:'M5 5h14v14H5z',install:'M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5'};
const icon=n=>`<svg viewBox="0 0 24 24" fill="${n==='play'||n==='stop'?'currentColor':'none'}" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${icons[n]}"/></svg>`;
document.querySelectorAll('[data-i]').forEach(i=>i.innerHTML=icon(i.dataset.i));
const esc=v=>String(v).replace(/[&<>"']/g,x=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[x]));
const defaults=['hot1i','tat2i','end1a','geo1r','kas2c','bes2a'];
const diff=['','Easy','Medium','Hard'];
let state={},config,catalog=[],recover=false,view='play',dirty=false,target='',noticeTimer;
const send=action=>window.ipc.postMessage(JSON.stringify({action,config,recover}));
function notice(msg,ok=true){
 clearTimeout(noticeTimer);
 $('notice').hidden=!msg;$('notice').textContent=msg;$('notice').className=ok?'':'error';
 if(msg&&ok)noticeTimer=setTimeout(()=>$('notice').hidden=true,7000);
 if(msg&&!ok)$('notice').scrollIntoView({block:'nearest'});
}
function modal(title,html){
 $('modalTitle').textContent=title;$('modalBody').innerHTML=html;
 if(!$('modal').open)$('modal').showModal();$('modal').scrollTop=0;
}
$('close').onclick=()=>$('modal').close();
function confirmAction(title,body,label,fn){
 modal(title,`<p>${body}</p><button class="wide primary" id="confirm">${label}</button>`);
 $('confirm').onclick=()=>{$('modal').close();fn()};
}
window.closeWarning=()=>state.updating?modal('Updating','<p>Wait for the update to finish.</p>'):modal('Keep the manager open',`<p>${state.waiting?'Use Cancel wait to cancel startup first.':state.installing?'Wait for the map import to finish.':'Minimize the window to keep playing. Stop the server before closing the manager.'}</p>`);
function button(action,label,symbol,kind='',disabled=false){
 return `<button data-do="${action}" class="${kind}" ${disabled?'disabled':''}>${icon(symbol)}${label}</button>`;
}
function show(v){
 if(state.player&&v==='host')return;
 view=v;
 for(const s of ['host','play','files'])$(s).hidden=s!==view;
 document.querySelectorAll('nav [data-view]').forEach(b=>b.classList.toggle('on',b.dataset.view===view));
 $('notice').hidden=true;render();
 if(v==='play'&&!state.scanning&&!state.waiting&&!state.client&&(!state.host||state.host.ready))send('scan');
 if(v==='files')send('addons');
 window.scrollTo(0,0);
}
const colors={Hoth:'#c0e6ff',Tatooine:'#e7ad74',Endor:'#93b880',Geonosis:'#e67a53',Kashyyyk:'#659f8d',Bespin:'#edae95',Naboo:'#638cd9',Kamino:'#8294b4','Rhen Var':'#bad4d6','Yavin IV':'#95c579'};
function mission(m){
 return `<span class="mission"><span class="planet" style="--tone:${colors[m.planet]||'#88aace'};--angle:${m.planet.charCodeAt(0)-8}deg"></span><div><strong>${esc(m.planet)}</strong><small>${esc(m.name)}</small></div></span>`;
}
function rotation(){
 $('count').textContent=config.maps.length;
 $('rotation').innerHTML=config.maps.map((id,i)=>{
   const m=catalog.find(m=>m.id===id),cw=m.era==='CW';
   const tool=(n,title,disabled)=>`<button title="${title}" aria-label="${title} ${esc(m.planet)}" class="icon" data-order="${n}" data-index="${i}" ${disabled?'disabled':''}>${icon(n)}</button>`;
   return `<div class="row"><span class="n">${String(i+1).padStart(2,'0')}</span>${mission(m)}<span class="era ${cw?'cw':''}">${cw?'Clone Wars':'Civil War'}</span><span class="side">${config.choose_side?(cw?'Republic':'Rebels'):'Auto'}</span><div class="flex tools">${tool('up','Move up',!i)}${tool('down','Move down',i===config.maps.length-1)}${tool('x','Remove',config.maps.length===1)}</div></div>`;
 }).join('');
 $('limit').textContent=`${config.maps.length} of 24 slots  ·  ${config.shuffle?'Random order':'In order'}`;
}
function render(){
 const h=state.host,game=state.game;
 const w=state.waiting;
 const ready=state.portConflict?'Ports in use':w||(h?.ready?'LAN ports open':h?'Loading map':'Stopped');
 $('dedicated').hidden=state.player;
 const selected=state.gog?state.gogPath:game;
 const locked=!!(w||h||state.installing||state.updating);
 $('selectGog').setAttribute('aria-pressed',!!state.gog);
 $('selectSteam').setAttribute('aria-pressed',!state.gog);
 $('gogOptions').hidden=!state.gog;
 $('edition').textContent=state.gog?(state.gogBuild||(selected?'GOG ready':'GOG needed')):'Steam 1058020';
 $('source').textContent=selected||(state.gog?state.gogError:'Install the Steam game in Game files.');
 document.querySelectorAll('.provider button').forEach(b=>b.disabled=locked);
 $('version').textContent='v'+state.version;
 $('update').disabled=!!(state.checking||state.updating);
 $('update').classList.toggle('available',!!state.newVersion);
 $('update').textContent=state.updating?'Installing…':state.checking?'Checking…':state.newVersion?'Update to '+state.newVersion:'Check for updates';
 $('processes').classList.toggle('blocked',!!state.portConflict);
 $('processes').textContent=state.portConflict?'The player opened Multiplayer before the server was ready. Return to the main menu, then restart the server.':w?w+' · Leave the game at the main menu. The server starts automatically.':h?
 ('Server PID '+h.pid+'   /   '+(state.client?'Player PID '+state.client:'Server only')+'   /   '+(h.ready?'Multiplayer → LAN → '+h.name:'Waiting for LAN ports 3657 and 3658…')):
 (state.gog?'GOG runs the dedicated server independently. ':'Steam tracks both processes. ')+(game?'Host & Play opens the Steam player first. Stay at the main menu until the server is ready.':'Server only starts without a local player.');
 const play=view==='play';
 $('hostTab').hidden=state.player;
 $('eyebrow').textContent=view==='host'?`${state.gog?'GOG':'Steam'}   /   ${ready}`:play?'Multiplayer   /   LAN':'Steam   /   1058020';
 $('title').textContent=view==='host'?(h?.name||config.name):play?'Play together':'Game files';
 $('title').title=$('title').textContent;
 let primary=button('install','Install via Steam','install','primary');
 if(view==='host'){
  const busy=state.scanning||state.installing||state.updating;
  if(w)primary=button('stop','Cancel wait','x');
  else if(h)primary=button('stop','Stop server','stop','danger')+button('restart','Restart','refresh');
  else if(selected)primary=(game?button('both','Host & Play','play','primary',busy):'')+button('start','Server only','server',game?'':'primary',busy);
  else if(state.gog)primary=button('gog_detect','Find GOG','refresh','primary',busy)+button('server_folder','Browse','folder','',busy);
  else primary+=button('detect','Detect game','refresh');
 }
 if(play)primary=(game?button('play',state.client?'Player open':'Play Battlefront','play','primary',state.scanning||locked||!!state.client):primary)+button('scan',state.scanning?'Searching…':'Find games','refresh','',state.scanning||!!w||!!state.client&&!h&&!state.gog);
 if(view==='files'&&game)primary=button('open','Open in Steam','box','primary');
 $('actions').innerHTML=primary;
 $('path').textContent=game||'Battlefront 2004 hasn’t been detected.';
 $('gameFolder').textContent=game||'No installation found in your Steam libraries.';
 $('status').textContent=h?`PID ${h.pid}  ·  ${ready}  ·  ${h.seconds}s  ·  ${h.retries} recoveries`:game?'Game files detected':'Waiting for game files';
 $('history').innerHTML=state.history.length?state.history.map(t=>`<div>${esc(t)}</div>`).join(''):'<p>No activity yet this session.</p>';
 $('stats').innerHTML=[['Player slots',config.players],['Bots per team',config.bots],['AI difficulty',diff[config.difficulty]],['Reinforcements',config.tickets],['Friendly fire',config.friendly_fire?'On':'Off']].map(([k,v])=>`<div>${k}<strong>${v}</strong></div>`).join('');
 const family=config.choose_side&&!config.friendly_fire;
 $('family').className=family?'':'warn';
 $('family').innerHTML=family?'<strong>Family co-op</strong>Everyone picks Rebels or Republic. Players can still choose the other side.':'<strong>Custom team rules</strong>Choose the Family preset for team selection and friendly fire off.';
 $('save').textContent=dirty?'Save changes':'Save profile';
 $('save').classList.toggle('primary',dirty);
 $('scan').hidden=true;
 $('target').textContent=h?.name||target||config.name;
 $('dual').textContent=h?(state.client?'Your player is open. Switch to the game and choose Multiplayer → LAN.':'To play here, stop the server first and select Host & Play.'):'';
 const games=h?.ready?[{name:h.name,ip:'This PC · Server ports open'}]:state.found;
 $('servers').innerHTML=state.portConflict?'<p>Return to the main menu. The Steam player is using both LAN ports. Restart the server from Hosting.</p>':h&&!h.ready?'<p>Waiting for the local server to load…</p>':state.client&&!h?'<p>Battlefront is open. Check Multiplayer → LAN inside the game.</p>':state.scanning?'<p>Looking for a Battlefront game on your LAN…</p>':games.length?games.map((s,i)=>`<div class="game"><div><strong>${esc(s.name)}</strong><small>${esc(s.ip)}</small></div>${s.name===$('target').textContent?'<span class="good">Your game</span>':`<button data-pick="${i}">Use this name</button>`}</div>`).join(''):'<p>No games found. Start the server and check that both PCs are on the same home network.</p>';
 $('scanHint').textContent=h?.ready?'Local status only. Check Multiplayer → LAN in Battlefront to confirm the game is visible.':state.client?'Stay at the main menu until the host is ready.':state.scanning?'The Play button unlocks when the search finishes.':'Find games before launching. You can also check Multiplayer → LAN inside Battlefront.';
 $('mods').innerHTML=(state.addons||[]).map(a=>`<div>${esc(a)}</div>`).join('');
 $('add').disabled=!game||!!h||state.installing;
 $('add').textContent=state.installing?'Installing…':'Install local map';
}
window.receive=s=>{
 if(!config&&s.action!=='init')return;
 state={...state,...s};
 document.querySelector('main').inert=!!state.updating;
 if(s.action==='init'){
   catalog=s.catalog;config=s.config;recover=s.recover;
   rotation();show('play');return;
 }
 if(['save','start','both','restart'].includes(s.action)&&s.ok){dirty=false;config=s.config;recover=s.recover;rotation()}
 if(s.action==='preview'&&s.ok){modal('Launch command',`<p>Read-only preview of the next server launch.</p><pre>${esc(s.preview)}</pre>`)}
 else if(s.action==='checked'&&s.ok&&state.newVersion)offerUpdate();
 else if(s.message)notice(s.message,s.ok);
 if(s.action==='stop'&&s.ok)target='';
 render();
};
function offerUpdate(){
 const version=esc(state.newVersion);
 if(state.host||state.waiting||state.installing||dirty)return notice('Save changes, stop hosting and finish map imports before updating to '+version+'.');
 confirmAction('Install '+version+'?', 'Download the Windows release from ooberguts/battlefront-command on GitHub and restart this launcher? Settings, game files and your family server name stay in place.','Install & restart',()=>send('update'));
}
$('update').onclick=()=>state.newVersion?offerUpdate():send('check');
function changed(){dirty=true;rotation();render()}
$('mix').onclick=()=>{for(let i=config.maps.length-1;i>0;i--){const j=Math.floor(Math.random()*(i+1));[config.maps[i],config.maps[j]]=[config.maps[j],config.maps[i]]}changed()};
$('reset').onclick=()=>{config.maps=[...defaults];changed()};
$('addMap').onclick=()=>{
 modal('Add maps',`<div class="fields"><input id="query" placeholder="Search maps" aria-label="Search maps"><select id="era" aria-label="Era"><option value="">Both eras</option><option value="CW">Clone Wars</option><option value="GCW">Galactic Civil War</option></select></div><div id="library"></div><button class="wide primary" id="done">Done</button>`);
 function search(){
  const q=$('query').value.toLowerCase();
  $('library').innerHTML=catalog.filter(m=>(!$('era').value||m.era===$('era').value)&&`${m.name} ${m.id} ${m.planet}`.toLowerCase().includes(q)).map(m=>`<div class="choice">${mission(m)}<span class="era">${m.era==='CW'?'Clone Wars':'Galactic Civil War'}</span><button data-map="${m.id}" ${config.maps.length>=24?'disabled':''}>+ Add</button></div>`).join('')||'<p>No matching maps.</p>';
  $('done').textContent=`Done  ·  ${config.maps.length} of 24 slots`;
 }
 $('library').onclick=e=>{const id=e.target.closest('[data-map]')?.dataset.map;if(id&&config.maps.length<24){config.maps.push(id);changed();search()}};
 $('query').oninput=search;$('era').onchange=search;$('done').onclick=()=>$('modal').close();search();$('query').focus();
};
$('edit').onclick=()=>{
 const number=(id,label,min,max)=>`<label>${label}<input type="number" name="${id}" min="${min}" max="${max}" value="${config[id]}" required></label>`;
 const toggle=(id,label,value=config[id])=>`<label class="toggle"><input type="checkbox" name="${id}" ${value?'checked':''}>${label}</label>`;
 modal('Server settings',`<form id="settings"><div class="fields">
 <label class="full">Server name<input name="name" value="${esc(config.name)}" maxlength="32" required pattern="[a-zA-Z0-9_][a-zA-Z0-9_ \\-]{0,31}"></label>
 <div class="flex full"><button type="button" data-preset="family">Family</button><button type="button" data-preset="big">Big battles</button><button type="button" data-preset="short">Quick rounds</button></div>
 ${number('players','Player slots',2,32)}${number('min_players','Minimum to start',0,32)}
 ${number('bots','Bots per team',0,32)}<label>AI difficulty<select name="difficulty">${diff.slice(1).map((name,i)=>`<option value="${i+1}" ${config.difficulty===i+1?'selected':''}>${name}</option>`).join('')}</select></label>
 ${number('tickets','Reinforcements per team',1,1000)}${number('spawn','Spawn protection (seconds)',0,10)}
 ${number('tps','Server tick rate (20–60)',20,60)}
 <div>${toggle('heroes','AI heroes')}${toggle('shuffle','Random map order')}</div>
 ${toggle('choose_side','Players choose team')}${toggle('friendly_fire','Friendly fire')}
 <div class="full">${toggle('recover','Restart after a crash (up to twice)',recover)}</div>
 </div><p>Changes apply on the next server start. Family presets leave team choice to players.</p><button class="primary wide">Apply to profile</button></form>`);
 const f=$('settings'),el=f.elements;
 f.querySelectorAll('[data-preset]').forEach(b=>b.onclick=()=>{
   const [bots,tickets,level,heroes]={family:[16,250,1,false],big:[32,500,2,true],short:[12,100,1,false]}[b.dataset.preset];
   el.bots.value=bots;el.tickets.value=tickets;el.difficulty.value=level;el.heroes.checked=heroes;
   el.choose_side.checked=true;el.friendly_fire.checked=false;el.min_players.value=1;
 });
 f.oninput=()=>el.min_players.setCustomValidity('');
 f.onsubmit=e=>{
   e.preventDefault();
   if(+el.min_players.value>+el.players.value){el.min_players.setCustomValidity('Minimum cannot exceed player slots.');el.min_players.reportValidity();return}
   for(const input of el)if(input.name&&input.name!=='recover')config[input.name]=input.type==='checkbox'?input.checked:input.name==='name'?input.value.trim():Number(input.value);
   recover=el.recover.checked;$('modal').close();changed();send('save');
 };
};
$('guide').onclick=()=>modal('Family game night',`
<h3>1 &nbsp; Install the 2004 Steam game</h3><p>Open Game files on every PC. Select Install via Steam, finish in Steam, then Detect game. Use matching versions and maps.</p>
<h3>2 &nbsp; Start the host</h3><p>On the host PC, use Hosting → Edit → Family. Select GOG for a separate server copy or Steam to use the Steam installation. Select Host & Play to play here or Server only to dedicate the PC. Keep the manager open and wait for “LAN ports open”. Minimize it during play. Each PC should be on the same private network.</p>
<h3>3 &nbsp; Join the family</h3><p>On each player PC, open Battlefront Play or the Play tab. Look for the matching name, launch the game and select Multiplayer → LAN. Choose Rebels in Galactic Civil War or Republic in Clone Wars. The game still allows switching sides.</p>
<h3>Playing on the host PC</h3><p>Sign into Steam first. Host & Play opens the game through Steam, waits for it to load, then starts a separate dedicated process. Stay at the menu until both ports are open. Stop server leaves your player running. If you quit the game, stop the server before starting Host & Play again.</p><p>The Steam edition shares one game ID. To select separate server files, open Hosting → GOG and choose Find GOG or Browse. Server only works with just the GOG installation.</p>
<h3>Can’t find the game?</h3><p>Close the game before searching again. Avoid guest Wi-Fi and check that private-network firewall rules allow Battlefront on UDP 3657 and 3658. Discovery also uses UDP 3657 in this launcher. No router port forwarding is needed.</p>`);
document.addEventListener('click',e=>{
 const b=e.target.closest('button');if(!b||b.disabled)return;
 const {view:v,do:op,order,index,pick}=b.dataset;
 if(v)show(v);
 if(pick!==undefined){target=state.host?.name||state.found[+pick].name;render()}
 if(order){
  const i=+index,arr=config.maps;
  if(order==='x'){if(arr.length>1)arr.splice(i,1)}
  else{const j=order==='up'?i-1:i+1;if(j>=0&&j<arr.length)[arr[i],arr[j]]=[arr[j],arr[i]]}
  changed();
 }
 if(!op||state.updating)return;
 if(op==='stop'&&state.waiting)return send('stop');
 if(op==='stop'||op==='restart')return confirmAction(op==='stop'?'Stop server?':'Restart server?','Players will disconnect and the current battle will end.',op==='stop'?'Stop server':'Restart server',()=>send(op));
 if(op==='add')return confirmAction('Install a trusted map','Close Battlefront. Select an extracted map folder containing addme.script and Data\\_LVL_PC. Game scripts can run in the game. Existing folders will be left alone.','Choose map folder',()=>send(op));
 if(op==='validate')return confirmAction('Verify in Steam?','Steam may restore modified game files. Back up any changes you want to keep first.','Verify files',()=>send(op));
 send(op);
});
send('init');
