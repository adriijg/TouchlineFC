// Capturas con datos de ejemplo. El mock de Tauri vive SOLO aquí (init script
// del navegador headless); la app no lo usa como comportamiento por defecto.
// Uso: npm run build && npx vite preview --port 4173 &
//      PLAYWRIGHT_CORE=/ruta/node_modules/playwright-core/index.mjs node tools/capture-screenshots.mjs
import { mkdir } from "node:fs/promises";

const { chromium } = await import(process.env.PLAYWRIGHT_CORE || "playwright-core");
const base = process.env.TOUCHLINE_URL || "http://127.0.0.1:4173";
const outDir = new URL("../screenshots/", import.meta.url).pathname;
await mkdir(outDir, { recursive: true });

const names = ["Portero Uno","Lateral Derecho","Central Uno","Central Dos","Lateral Izquierdo","Pivote","Interior Uno","Interior Dos","Extremo Derecho","Delantero","Extremo Izquierdo","Suplente Uno","Suplente Dos","Suplente Tres","Suplente Cuatro","Suplente Cinco","Suplente Seis","Suplente Siete"];
const pos = [0,3,5,5,7,10,14,14,23,25,27,0,5,14,18,23,25,7];
const squad = names.map((name,i)=>({playerid:1000+i,name,ovr:88-i,pot:90-i,position_id:pos[i],jersey:i+1,contract_until:2028,wage:60000-i*2000,release_clause:80000000,nationality_id:45,transfer_listed:i===16,loan_listed:false,apps:12,minutes_played:900-i*40,recent_minutes_14d:180,match_minutes:[{date_int:20251210,mins:90,rating:7.4,position:pos[i]}],goals:i===9?9:i===8?5:1,assists:i===10?6:2,avg_rating:7.2,yellow_cards:i===5?4:1,red_cards:0,clean_sheets:i===0?5:0,xg:i===9?7.5:null,squad_role:i<11?1:3,age:24+(i%8),morale:{morale:78,contract:70,playtime:75,team_perf:80,player_perf:76},comp_stats:[]}));
const fixtures=[
 {day:20,month:12,year:2025,match_time:"21:00",home_team_id:240,away_team_id:243,home_name:"Real Ejemplo",away_name:"Rival FC",comp_name:"Premier League",is_home:true,home_goals:null,away_goals:null,played:false},
 {day:10,month:12,year:2025,match_time:"21:00",home_team_id:240,away_team_id:241,home_name:"Real Ejemplo",away_name:"Otro FC",comp_name:"FA Cup",is_home:true,home_goals:2,away_goals:1,played:true},
 {day:7,month:1,year:2026,match_time:"20:00",home_team_id:242,away_team_id:240,home_name:"Tercero FC",away_name:"Real Ejemplo",comp_name:"FA Cup",is_home:false,home_goals:null,away_goals:null,played:false},
];
const teams=["Real Ejemplo","Rival FC","Otro FC","Tercero FC"].map((name,i)=>({team_id:240+i,name,pos:i+1,played:16,won:11-i,drawn:3,lost:2+i,gf:32-i*4,ga:14+i*3,gd:18-i*7,pts:36-i*5}));
const standings=[
 {league_id:13,league_name:"Premier League",is_women:false,teams,leaders:{scorers:[{player_id:1009,name:"Delantero",team_id:240,team_name:"Real Ejemplo",apps:12,value:9}],assisters:[],clean_sheets:[],yellows:[],reds:[],ratings:[]},fixtures:fixtures.map((f,i)=>({matchday:i+1,day:f.day,month:f.month,year:f.year,date_int:f.year*10000+f.month*100+f.day,match_time:f.match_time,home_team_id:f.home_team_id,away_team_id:f.away_team_id,home_name:f.home_name,away_name:f.away_name,home_goals:f.home_goals,away_goals:f.away_goals,played:f.played}))},
 {league_id:99,league_name:"FA Cup",is_women:false,teams:[],leaders:{scorers:[],assisters:[],clean_sheets:[],yellows:[],reds:[],ratings:[]},fixtures:[]},
];
const liveState={schema_version:1,in_cm:true,user_team_id:240,user_team_name:"Real Ejemplo",user_league_id:13,is_national_team:false,transfer_budget:45000000,career_date:{day:16,month:12,year:2025,hour:12,minute:0},trigger_event:"mock",updated_at:1,squad,fixtures,matchups:[],standings,comp_progress:[{season:2025,comp_name:"Premier League",won_trophy:false},{season:2025,comp_name:"FA Cup",won_trophy:false}],transfer_history:[],all_player_stats:squad.map(p=>({ea_player_id:p.playerid,player_name:p.name,ea_team_id:240,team_name:"Real Ejemplo",apps:p.apps,goals:p.goals,assists:p.assists,clean_sheets:p.clean_sheets,yellow_cards:p.yellow_cards,red_cards:0,avg_rating:7.2})),player_links:squad.map(p=>({ea_player_id:p.playerid,ea_team_id:240,jersey:p.jersey}))};
const inbox=[
 {id:1,created_at:"",in_game_date:"16/12/2025",category:"sanction_alert",sender_name:"Competición",sender_team_id:null,ea_player_id:1005,player_name:"Pivote",subject:"Apercibido de sanción",body:"Pivote acumula 4 amarillas: la próxima le costará un partido.",payload_json:"{}",status:"unread",requires_action:false},
 {id:2,created_at:"",in_game_date:"11/12/2025",category:"match_summary",sender_name:"Cuerpo técnico",sender_team_id:null,ea_player_id:null,player_name:null,subject:"Resumen: Real Ejemplo 2-1 Otro FC",body:"Victoria en FA Cup con goles del Delantero y el Extremo Derecho.",payload_json:"{}",status:"read",requires_action:false},
 {id:4,created_at:"",in_game_date:"16/12/2025",category:"transfer_offer",sender_name:"Rival FC",sender_team_id:241,ea_player_id:1009,player_name:"Delantero",subject:"Oferta formal por Delantero (80,0 M€)",body:"El Rival FC paga la cláusula de rescisión de Delantero (80,0 M€). El club no puede bloquear la salida, pero el jugador aún puede decidir quedarse.",payload_json:JSON.stringify({offered_fee:80000000,max_fee:80000000,buyer_team_id:241,buyer_team_name:"Rival FC",buyer_ovr:84,buyer_budget:120000000,estimated_value:65000000,release_clause:80000000,contract_years_left:2}),status:"unread",requires_action:true},
 {id:3,created_at:"",in_game_date:"15/12/2025",category:"player_talk",sender_name:"Delantero",sender_team_id:null,ea_player_id:1009,player_name:"Delantero",subject:"Respuesta de Delantero",body:"Gracias, míster. Seguiré trabajando para el equipo.",payload_json:"{}",status:"read",requires_action:false},
];
const played=[{id:1,season_label:"2025/26",match_date_int:20251210,match_date:"10/12/2025",comp_id:99,comp_name:"FA Cup",user_team_name:"Real Ejemplo",home_team_name:"Real Ejemplo",away_team_name:"Otro FC",user_goals:2,opp_goals:1,is_home:true,source:"mock",home_possession:58,away_possession:42,home_shots:14,away_shots:8,home_shots_on_target:6,away_shots_on_target:3,events:[{minute:23,event_type:"goal",ea_player_id:1009,player_name:"Delantero",team_name:"Real Ejemplo",detail:""},{minute:71,event_type:"goal",ea_player_id:1008,player_name:"Extremo Derecho",team_name:"Real Ejemplo",detail:""}],players:squad.slice(0,11).map((p,i)=>({ea_player_id:p.playerid,player_name:p.name,position_id:p.position_id,minutes_played:90,goals:i===9?1:i===8?1:0,assists:i===10?1:0,yellow_cards:0,red_cards:0,clean_sheets:0,saves:i===0?3:0,rating:7.4,is_starter:true,is_motm:i===9}))}];
const news=[
 {id:5,dedupe_key:"resultado:1",season_label:"2025/26",in_game_date:"10/12/2025",date_int:20251210,category:"resultado",importance:2,source_type:"played_match",source_id:1,headline:"Real Ejemplo gana 2-1 a Otro FC en FA Cup",body:"Victoria del Real Ejemplo por 2-1 ante Otro FC en FA Cup. Goleadores: Delantero, Extremo Derecho.",payload_json:JSON.stringify({nav:"calendar"}),ea_player_id:null,ea_team_id:null,is_read:false,created_at:""},
 {id:4,dedupe_key:"lesion:1",season_label:"2025/26",in_game_date:"14/12/2025",date_int:20251214,category:"lesion",importance:2,source_type:"injury",source_id:1,headline:"Suplente Dos, baja por molestia muscular",body:"Parte médico de Touchline FC: Suplente Dos sufre una molestia muscular. Baja estimada de 14 días; alta prevista el 28/12/2025.",payload_json:JSON.stringify({nav:"squad",ea_player_id:1012}),ea_player_id:1012,ea_team_id:null,is_read:false,created_at:""},
 {id:3,dedupe_key:"hito:1009:goals:10",season_label:"2025/26",in_game_date:"10/12/2025",date_int:20251210,category:"hito",importance:2,source_type:"milestone",source_id:null,headline:"Delantero alcanza los 10 goles esta temporada",body:"Delantero suma ya 10 goles esta temporada con Real Ejemplo.",payload_json:JSON.stringify({nav:"squad",ea_player_id:1009}),ea_player_id:1009,ea_team_id:null,is_read:true,created_at:""},
 {id:2,dedupe_key:"fichaje:1",season_label:"2025/26",in_game_date:"1/8/2025",date_int:20250801,category:"fichaje",importance:3,source_type:"transfer",source_id:1,headline:"Delantero ficha por Real Ejemplo",body:"Delantero llega a Real Ejemplo procedente de Otro FC por 30,0 M€.",payload_json:JSON.stringify({nav:"market",ea_player_id:1009}),ea_player_id:1009,ea_team_id:null,is_read:true,created_at:""},
 {id:1,dedupe_key:"competicion:lider:13:240:20251216",season_label:"2025/26",in_game_date:"16/12/2025",date_int:20251216,category:"competicion",importance:1,source_type:"leader",source_id:null,headline:"Real Ejemplo lidera Premier League",body:"Real Ejemplo encabeza Premier League con 36 puntos.",payload_json:JSON.stringify({nav:"leagues"}),ea_player_id:null,ea_team_id:240,is_read:false,created_at:""},
];
const talkDeltas=[{ea_player_id:1009,morale_delta:6,days_ago:10,talk_type:"praise",in_game_date:"6/12/2025"}];
const mock={liveState,inbox,played,standings,fixtures,news,talkDeltas,
 overview:{career_name:"Carrera de ejemplo",season_label:"2025/26",leagues_count:2,teams_count:4,players_count:18},
 archive:[{season_label:"2024/25",user_team_name:"Real Ejemplo",league_name:"Premier League",league_pos:3,played:38,won:22,drawn:9,lost:7,gf:68,ga:38,pts:75,trophies:"FA Cup"}],
 transfers:[{id:1,season_label:"2025/26",in_game_date:"1/8/2025",ea_player_id:1009,player_name:"Delantero",from_team_id:241,from_team_name:"Otro FC",to_team_id:240,to_team_name:"Real Ejemplo",fee:30000000,wage:60000,transfer_type:"signing",notes:""}],
 injuries:[{id:1,ea_player_id:1012,player_name:"Suplente Dos",injury_name:"Molestia muscular",severity:"mild",cause:"Entrenamiento",start_date:"14/12/2025",expected_return_date:"28/12/2025",duration_days:14,remaining_days:12,status:"active",resolved_date:"",injury_zone:"muslo",fitness_impact:55,fitness_restored:false}],
 promises:[{id:1,ea_player_id:1011,player_name:"Suplente Uno",promise_type:"playing_time",baseline_minutes:200,baseline_matches:4,target_delta_minutes:180,created_date:"1/12/2025",deadline_date:"31/12/2025",status:"active",resolved_date:""}],
};

const browser=await chromium.launch();
const page=await browser.newPage({viewport:{width:1280,height:900}});
await page.addInitScript((m)=>{
  let cbId=0;
  let conv=null;
  const convScripts={
    motivate:{
      opening:"¿Qué necesitas, míster? Estoy enchufado: 180' en los últimos 14 días y nota media reciente de 7,20.",
      turns:[
        [{id:"confianza",tone:"Confianza",label:"Confío en ti. Eres importante para este equipo.",hint:"Refuerzo positivo"},{id:"reto",tone:"Reto",label:"Quiero que des un paso adelante y lideres al equipo.",hint:"Exigencia con ambición"},{id:"apoyo",tone:"Apoyo personal",label:"Estoy aquí para lo que necesites, dentro y fuera del campo.",hint:"Cercanía"}],
        [{id:"t1_compromiso",tone:"Compromiso",label:"Te daré continuidad para que cojas confianza partido a partido.",hint:"Palabra concreta del mánager"},{id:"t1_apoyo",tone:"Apoyo",label:"El vestuario y yo estamos contigo, no estás solo en esto.",hint:"Cercanía y confianza"},{id:"t1_presion",tone:"Presión",label:"Necesito que reacciones ya: el equipo no puede esperar.",hint:"Amenaza suave"}],
        [{id:"cierre_cercano",tone:"Cierre cercano",label:"Cuento contigo. Hablamos cuando lo necesites.",hint:"Puerta abierta"},{id:"cierre_exigente",tone:"Cierre exigente",label:"Ahora a demostrarlo en el campo.",hint:"A rendir"},{id:"cierre_breve",tone:"Cierre breve",label:"Eso es todo. A trabajar.",hint:"Frío y directo"}],
      ],
      reactions:["Eso es lo que necesitaba escuchar, míster.","Vale, así sí. Me gusta que lo hablemos claro."],
      resolution:{outcome:"positive",morale_delta:9,reply:"Gracias, míster. Salgo con más confianza.",context_note:"Moral media (78%): buen momento para motivar. Conversación: rapport +6 (+3 a la moral).",promise_target_minutes:null,stays:null,stay_score:null,new_clause:null},
    },
    clause_stay:{
      opening:"Míster, el Rival FC ha pagado mi cláusula de 80,0 M€. Tengo que decidir si me voy o me quedo. Estoy a gusto aquí, juego 180' cada dos semanas, pero la oferta está sobre la mesa.",
      turns:[
        [{id:"proyecto",tone:"Apelar al proyecto",label:"Eres titular importante de este proyecto y quiero construir contigo, no sin ti.",hint:"Rol y futuro deportivo"},{id:"oferta_economica",tone:"Oferta económica",label:"Te renuevo ahora: 72000€/sem, 4 años y cláusula de 120,0 M€.",hint:"Firma inmediata"},{id:"presion_contractual",tone:"Presión contractual",label:"Tienes contrato hasta 2028. Piénsalo bien antes de irte así.",hint:"Recordatorio del contrato"}],
        [{id:"t1_compromiso",tone:"Compromiso",label:"Firmamos hoy la renovación y tu cláusula sube a 120,0 M€.",hint:"Palabra concreta del mánager"},{id:"t1_apoyo",tone:"Apoyo",label:"Aquí tienes un vestuario que te respeta y una afición que te quiere.",hint:"Cercanía y confianza"},{id:"t1_presion",tone:"Presión",label:"Si te vas ahora, cierras la puerta a volver algún día.",hint:"Amenaza suave"}],
        [{id:"cierre_cercano",tone:"Cierre cercano",label:"Quédate y hacemos historia aquí, juntos.",hint:"Apelación emocional"},{id:"cierre_exigente",tone:"Ultimátum",label:"Decide ya: el club necesita saberlo hoy mismo.",hint:"Presión por decidir"},{id:"cierre_breve",tone:"Respeto",label:"La decisión es tuya; la oferta está sobre la mesa.",hint:"Sin presión"}],
      ],
      reactions:["Eso es lo que necesitaba escuchar, míster.","Vale, así sí. Me convence tu planteamiento."],
      resolution:{outcome:"stays",morale_delta:12,reply:"Me quedo, míster. Con la renovación firmada no necesito irme a ningún sitio.",context_note:"Renueva y se queda (+20% salarial, 4 años); pesaron tus 180' en los últimos 14 días. Conversación: rapport +8 (+12 a la probabilidad de quedarse).",promise_target_minutes:null,stays:true,stay_score:95,new_clause:120000000},
    },
  };
  const convView=()=>({session_id:99,player_name:conv.playerName,topic:conv.topic,turn:conv.turn,total_turns:3,mood:conv.turn===0?"abierto":"receptivo",transcript:conv.transcript,options:conv.resolution?[]:convScripts[conv.topic].turns[conv.turn],blocked_reason:null,resolution:conv.resolution});
  window.__TAURI_INTERNALS__={
    transformCallback:(cb)=>{const id=++cbId;window[`_${id}`]=cb;return id;},
    unregisterCallback:()=>{},
    convertFileSrc:(p)=>p,
    invoke:async(cmd,args={})=>{
      const map={
        get_default_paths:{base_dir:"",seed_dir:"",seed_ready:true,careers_dir:"",bridge_dir:""},
        list_careers:[{name:"Carrera de ejemplo",path:"ejemplo.db",size_bytes:123456}],
        get_assets_status:{crests_count:0,flags_count:0,faces_count:0},
        get_bridge_status:{bridge_dir:"",watching:true,last_state:m.liveState,pending_command:null},
        detect_live_editor:{le_install_dir:null,launcher_exists:false},
        open_career:m.overview,get_career_overview:m.overview,
        list_leagues:[{id:13,name:"Premier League",country:"España",tier:1,teams_count:4}],
        list_teams:[{id:1,ea_team_id:240,name:"Real Ejemplo",league_id:13,ovr:85,players_count:18}],
        list_nationalities:["España"],list_players:[],
        get_career_rules:{salary_cap_enabled:false,dynamic_difficulty_enabled:false,realism_preset:"realista",fatigue_multiplier:1,growth_multiplier:1},
        list_inbox_messages:m.inbox,list_player_promises:m.promises,list_player_injuries:m.injuries,
        list_transfer_history:m.transfers,list_pending_transfers:[],list_played_matches:m.played,
        sync_career_fixtures_cache:m.fixtures,sync_live_standings_cache:m.standings,
        list_season_archive:m.archive,generate_sanction_alerts:0,
        sync_live_transfer_history:m.transfers,sync_played_matches_from_state:m.played,
        list_prior_club_season_stats:[],process_due_pending_transfers:[],
        evaluate_player_promises:m.promises,
        evaluate_or_simulate_injuries:{injuries:m.injuries,newly_injured_ids:[],newly_recovered_ids:[]},
        is_team_national:false,get_squad_medical_profiles:[],
        list_standings_seasons:["2025/26"],get_standings_history:m.standings,list_league_champions:[],
        get_player_by_ea_id:null,
        list_news:m.news,generate_news_backfill:m.news,mark_news_read:null,
        list_talk_deltas:m.talkDeltas,
        convince_player_to_stay:{stays:true,outcome:"stays",morale_delta:10,reply:"Me quedo, míster. Con la renovación firmada no necesito irme a ningún sitio.",context_note:"Renueva y se queda (+20% salarial, 4 años); pesaron tus 180' en los últimos 14 días.",stay_score:88,new_clause:120000000,message:"Delantero renueva y se queda pese a la cláusula pagada"},
        talk_to_player:{message:"Charla motivadora con Delantero",morale_delta:4,reply:"Gracias, míster. Con la nota que llevo y los minutos que estoy teniendo, quiero seguir empujando.",outcome:"positive",context_note:"Nota media reciente 7.40 y 180 minutos en 14 días.",promise_target_minutes:null},
        send_bridge_command:{id:"cmd-mock",action:args.action||"",created_at:1},
      };
      if(cmd==="start_player_conversation"){
        const script=convScripts[args.topic]||convScripts.motivate;
        conv={topic:args.topic in convScripts?args.topic:"motivate",playerName:args.playerName||"Delantero",turn:0,transcript:[{speaker:"player",text:script.opening}],resolution:null};
        return convView();
      }
      if(cmd==="reply_player_conversation"){
        const script=convScripts[conv.topic];
        const chosen=script.turns[conv.turn].find(o=>o.id===args.optionId);
        conv.transcript.push({speaker:"manager",text:chosen?chosen.label:args.optionId});
        conv.turn+=1;
        if(conv.turn>=3){conv.resolution=script.resolution;conv.transcript.push({speaker:"player",text:script.reactions[1]+" "+script.resolution.reply});}
        else conv.transcript.push({speaker:"player",text:script.reactions[conv.turn-1]});
        return convView();
      }
      if(cmd.startsWith("plugin:event|")) return 1;
      if(cmd in map) return map[cmd];
      return [];
    },
  };
},mock);
page.on("pageerror",e=>console.log("PAGEERROR",e.message));page.on("console",m=>{if(m.type()==="error")console.log("CONSOLE",m.text())});
await page.goto(base,{waitUntil:"networkidle"});
await page.waitForTimeout(800);
// Abrir la carrera de ejemplo desde el launcher
const careerBtn=page.getByRole("button",{name:"Abrir"}).first();
if(await careerBtn.count()){await careerBtn.click().catch(()=>{});await page.waitForTimeout(1200);}
const shots=[["Inicio · HUB del Mánager","01-hub"],["Plantilla y Enfermería","02-plantilla-pizarra"],["Club, Economía y Directiva","03-club"],["Buzón de Mensajes","04-buzon"],["Calendario y Próximos Partidos","05-calendario"],["Ligas, Clasificaciones y Estadísticas","06-competiciones"],["Trayectoria Histórica","07-carrera"],["Noticias del Club","08-noticias"]];
for(const [title,file] of shots){
  const btn=page.locator(`button[title="${title}"]`).first();
  if(await btn.count()){await btn.click();await page.waitForTimeout(700);}
  await page.screenshot({path:`${outDir}${file}.png`});
  console.log(file);
}
// Conversación con jugador: Plantilla -> ficha del Delantero -> Motivar -> decisión
const squadBtn=page.locator('button[title="Plantilla y Enfermería"]').first();
if(await squadBtn.count()){await squadBtn.click();await page.waitForTimeout(700);}
const pitchPlayer=page.locator(".fm-pitch-player",{hasText:"Delantero"}).first();
if(await pitchPlayer.count()){await pitchPlayer.click();await page.waitForTimeout(700);}
const motivateBtn=page.locator("button.talk-btn",{hasText:"Motivar"}).first();
if(await motivateBtn.count()){await motivateBtn.click();await page.waitForTimeout(900);}
const firstOption=page.locator("button.chat-option").first();
if(await firstOption.count()){await firstOption.click();await page.waitForTimeout(700);}
await page.screenshot({path:`${outDir}09-hablar-jugador.png`});
console.log("09-hablar-jugador");
// Cláusula pagada: Buzón -> oferta -> Negociar -> conversación para que se quede
await page.mouse.click(30,30);await page.waitForTimeout(500);
const inboxBtn=page.locator('button[title="Buzón de Mensajes"]').first();
if(await inboxBtn.count()){await inboxBtn.click();await page.waitForTimeout(700);}
const offerMsg=page.locator("text=Oferta formal por Delantero").first();
if(await offerMsg.count()){await offerMsg.click();await page.waitForTimeout(500);}
const negotiateBtn=page.getByRole("button",{name:"Negociar",exact:true}).first();
if(await negotiateBtn.count()){await negotiateBtn.click();await page.waitForTimeout(700);}
const talkBtn=page.locator("button",{hasText:"para que se quede"}).first();
if(await talkBtn.count()){await talkBtn.click();await page.waitForTimeout(900);}
const clauseOption=page.locator("button.chat-option").first();
if(await clauseOption.count()){await clauseOption.click();await page.waitForTimeout(700);}
await page.screenshot({path:`${outDir}10-clausula-convencer.png`});
console.log("10-clausula-convencer");
// Resolver la conversación de cláusula (decisiones 2 y 3)
for(let i=0;i<2;i++){
  const opt=page.locator("button.chat-option").first();
  if(await opt.count()){await opt.click();await page.waitForTimeout(700);}
}
await page.screenshot({path:`${outDir}11-clausula-resolucion.png`});
console.log("11-clausula-resolucion");
await browser.close();
