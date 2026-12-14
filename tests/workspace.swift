import AppKit
import WebKit
// Simulated IPC only. No microphone, model files or external API calls.
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
try FileManager.default.createDirectory(atPath:".local",withIntermediateDirectories:true)
let web = WKWebView(frame:NSRect(x:0,y:0,width:1020,height:720))
let win = NSWindow(contentRect:web.frame,styleMask:.borderless,backing:.buffered,defer:false)
win.contentView=web
win.orderFrontRegardless()
web.load(URLRequest(url: URL(string:"http://127.0.0.1:5198/tests/workspace.html")!))
@MainActor func executeTests() async throws {
 func pause(_ ms:Int=200)async throws {try await Task.sleep(nanoseconds:UInt64(ms)*1000000)}
 func waitUntil(_ expr:String, timeoutMs:Int=5000)async throws {
  let steps = max(1, timeoutMs / 50)
  for _ in 0..<steps {
   if let ok = try? await web.evaluateJavaScript("Boolean(\(expr))") as? Bool, ok { return }
   try await pause(50)
  }
 }
 func run(_ code:String)async throws{
 let value=try await web.evaluateJavaScript(code)
 if let v=value {print(v)}
 try await pause()
 }
 func check(_ name:String)async throws{
 let cfg=WKSnapshotConfiguration()
 cfg.snapshotWidth=NSNumber(value:Double(web.bounds.width))
 let img=try await web.takeSnapshot(configuration:cfg)
 let rep=NSBitmapImageRep(data:img.tiffRepresentation!)!
 try rep.representation(using:.png,properties:[:])!.write(to:URL(fileURLWithPath:".local/screen-"+name+".png"))
 }
 // Wait for cold Vite dependency optimization and initial React mount.
 var ready = false
 for _ in 0..<120 {
  if let ok = try? await web.evaluateJavaScript("Boolean(document.querySelector('.brand'))") as? Bool, ok {
   ready = true
   break
  }
  try await pause(250)
 }
 if !ready {
  let body = (try? await web.evaluateJavaScript("document.body.innerText")) as? String ?? ""
  throw NSError(domain: "workspace", code: 1, userInfo: [NSLocalizedDescriptionKey: "Timed out waiting for .brand; body=\(body)"])
 }
 try await run("""
 window.tap=(selector)=>{const elem=document.querySelector(selector);if(!elem || elem.disabled)throw Error(selector);elem.click()};
 window.type=(selector,value)=>{let node=document.querySelector(selector);Object.getOwnPropertyDescriptor(Object.getPrototypeOf(node),"value").set.call(node,value);node.dispatchEvent(new Event("input",{bubbles:true}))};
 document.body.innerText.slice(0,120)
 """)
 try await run("""
 window.key=(code,opts={})=>{(document.querySelector("dialog[open]")||window).dispatchEvent(new KeyboardEvent("keydown",{bubbles:true,cancelable:true,code,key:code,...opts}))};
 window.checkTest=(x,msg)=>{if(!x)throw Error(msg)};
 window.menuKey=(el,key)=>el.dispatchEvent(new KeyboardEvent("keydown",{key,bubbles:true,cancelable:true}));
 window.openPicker=sel=>{let n=document.querySelector(sel);n.focus();menuKey(n,"ArrowDown")};
 window.options=()=>Array.from(document.querySelectorAll('.modelOption'),x=>x.dataset.choice).join(',');
 window.pick=v=>{const item=Array.from(document.querySelectorAll('.modelOption')).find(n=>n.dataset.choice===v);checkTest(item,'missing '+v);item.focus();menuKey(item,"Enter")};
 window.choose=(sel,v)=>{openPicker(sel);setTimeout(()=>pick(v),55)}
 void 0;
 """)
 try await run("checkTest(document.querySelector('.brand').textContent.trim()==='Murmink','product name')")
 try await check("workspace")
 try await run("key('Comma',{metaKey:true})")
 try await run("choose('.page-settings .choiceTrigger','en')")
 try await run("tap('nav button:first-child')")
 try await check("home-en")
 try await run("key('Comma',{metaKey:true})")
 try await run("choose('.page-settings .choiceTrigger','zh')")
 try await run("tap('nav button:first-child')")
 try await run("void transcribing()")
 try await run("checkTest(document.querySelector('.result article').textContent==='A pending transcript','early preview');void state('idle')")
 try await run("checkTest(!document.querySelector('.useOriginal')&&!document.querySelector('.result article'),'cancel preview');void transcribing()")
 try await check("pending")
 try await run("checkTest(!document.querySelector('.result button'),'preview only');void state('idle')")
 try await run("key('Digit6',{metaKey:true})")
 try await waitUntil("document.querySelector('.historyEmpty')")
 try await run("checkTest(document.querySelector('.historyEmpty')&&!savedConfig().keepHistory,'history opt-in');tap('header .switch')")
 try await run("checkTest(savedConfig().keepHistory && savedConfig().historyDays===7,'history setting');void populate()")
 try await waitUntil("document.querySelectorAll('.historyEntry').length===3")
 try await run("checkTest(document.querySelectorAll('.historyEntry').length===3,'history render')")
 try await run("checkTest(document.querySelector('header .switch').dataset.state==='checked','switch state');key('Digit1',{metaKey:true})")
 try await run("key('Digit6',{metaKey:true})")
 try await check("history")
 try await run("openPicker('.historyToolbar .choiceTrigger')")
 try await check("retention")
 try await run("checkTest(options()==='7,30,0','retention options');pick('0')")
 try await run("checkTest(savedConfig().historyDays===0,'keep forever');choose('.historyToolbar .choiceTrigger','7')")
 try await run("checkTest(savedConfig().historyDays===0,'shorten only with confirmation');tap('.historyDialog button[type=button]')")
 try await run("checkTest(savedConfig().historyDays===0,'cancel shortening');choose('.historyToolbar .choiceTrigger','7')")
 try await run("tap('.historyDialog .danger')")
 try await run("checkTest(savedConfig().historyDays===7,'confirmed seven days')")
 try await run("key('KeyF',{metaKey:true});checkTest(document.activeElement===document.querySelector('.historyToolbar input'),'history focus');type('.historyToolbar input','周二')")
 try await waitUntil("document.querySelectorAll('.historyEntry').length===1")
 try await run("checkTest(document.querySelectorAll('.historyEntry').length===1&&document.querySelector('.historyText').textContent.includes('周二'),'search original');tap('.copyEntry')")
 try await run("checkTest(window.copied===window.records[0].raw,'copy original');tap('.showOriginal')")
 try await run("checkTest(document.querySelector('.historyText').textContent===window.records[0].text,'edited');tap('.removeEntry')")
 try await run("tap('.historyDialog button[type=button]')")
 try await run("checkTest(window.records.length===3,'cancel delete');tap('.removeEntry')")
 try await run("tap('.historyDialog .danger')")
 try await run("checkTest(window.records.length===2,'delete one');type('.historyToolbar input','')")
 try await run("tap('.clearHistory')")
 try await run("tap('.historyDialog .danger')")
 try await waitUntil("document.querySelector('.historyEmpty')")
 try await run("checkTest(!window.records.length&&document.querySelector('.historyEmpty'),'clear history');key('Digit1',{metaKey:true})")
 try await run("""
 window.speechMenu='.quickPicker:first-of-type';window.writerMenu='.quickPicker:last-of-type';
 checkTest(!document.querySelector('.flow select'),'custom controls');
 openPicker(speechMenu)
 """)
 try await check("speech-picker")
 try await run("checkTest(options()==='apple,qwenLarge,api/speech','speech filtering '+options());pick('qwenLarge')")
 try await run("checkTest(savedConfig().engine==='qwenLarge'&&document.querySelector('.page-home'),'speech switch');openPicker(writerMenu)")
 try await check("writer-picker")
 try await run("checkTest(options()==='ollama/gemma:2b,api/writer,off','writer filtering '+options());pick('api/writer')")
 try await run("checkTest(savedConfig().writeId==='writer'&&document.querySelector('.page-home'),'writing switch');void failedEdit()")
 try await run("checkTest(!document.querySelector('.result article,.copyResult'),'no fallback');tap('.retryEdit')")
 try await run("checkTest(window.retried===42&&document.querySelector('.result article'),'retry succeeds');tap('.result .flat');choose(speechMenu,'api/speech')")
 try await run("checkTest(savedConfig().engine==='remote'&&savedConfig().speechId==='speech','remote');choose(writerMenu,'ollama/gemma:2b')")
 try await run("checkTest(savedConfig().connections.find(x=>x.id===savedConfig().writeId).model==='gemma:2b','ollama');choose(writerMenu,'off')")
 try await run("checkTest(savedConfig().writeId===''&&!document.body.innerText.includes('本地规则'),'disable');choose(speechMenu,'apple')")
 try await run("key('Digit3',{metaKey:true})")
 try await check("prompt")
 try await run("""
 checkTest(document.querySelectorAll('textarea').length===1&&!document.querySelector('header button,.presets')&&!/试跑|风格|保存更改/.test(document.body.innerText),'prompt cleanup');
 type('textarea','');
 """)
 try await pause(200)
 try await run("checkTest(document.querySelector('textarea').value==='','clearing the prompt');window.delayOnce=true;type('textarea','一');type('textarea','第二版');")
 try await pause(175)
 try await run("type('textarea','最终版');key('Digit1',{metaKey:true})")
 try await pause(500)
 try await run("checkTest(savedConfig().prompt==='最终版'&&document.querySelector('.page-home'),'flush on navigation');key('Digit3',{metaKey:true})")
 try await run("checkTest(document.querySelector('textarea').value==='最终版','restore after navigate');tap('.promptEditor button')")
 try await pause(200)
 try await run("checkTest(savedConfig().prompt==='保留语义。','reset');window.failOnce=true;type('textarea','重试测试')")
 try await waitUntil("document.querySelector('[role=alert]')")
 try await run("checkTest(document.querySelector('[role=alert]'),'visible failure');tap('[role=alert] button')")
 try await waitUntil("savedConfig().prompt==='重试测试'&&!document.querySelector('[role=alert]')")
 try await run("checkTest(savedConfig().prompt==='重试测试'&&!document.querySelector('[role=alert]'),'retry');void state('recording')")
 try await run("type('textarea','听写期间修改')")
 try await pause(200)
 try await run("checkTest(savedConfig().prompt==='重试测试','queue while busy');void state('idle')")
 try await waitUntil("savedConfig().prompt==='听写期间修改'")
 try await run("checkTest(savedConfig().prompt==='听写期间修改','flush when idle');key('Digit1',{metaKey:true})")
 try await run("choose(writerMenu,'api/writer')")
 try await run("key('Digit4',{metaKey:true})")
 try await check("api")
 try await run("checkTest(!document.body.innerText.includes('本地规则'),'connections');tap('button.provider.openai')")
 try await check("add")
 try await run("type('dialog input[name=model]','new-writer');type('dialog input[type=password]','fixture')")
 try await run("checkTest(savedConfig().connections.length===3,'no partial secrets');tap('dialog [type=submit]')")
 try await run("checkTest(savedConfig().connections.length===4&&savedConfig().writeId==='writer','connection commit');key('Digit1',{metaKey:true})")
 try await run("openPicker(writerMenu)")
 try await run("checkTest(document.querySelectorAll('.modelOption').length===4,'no duplicate local writer');menuKey(document.activeElement,'Escape')")
 try await run("tap('.keyHint')")
 try await check("shortcuts")
 try await run("tap('.keyRecorder')")
 try await run("key('KeyS',{metaKey:true})")
 try await run("checkTest(document.querySelector('.shortcuts .warning'),'shortcut conflict');key('Escape')")
 try await run("checkTest(!document.querySelector('.listening'),'cancel');tap('.keyRecorder')")
 try await run("key('KeyJ',{ctrlKey:true,shiftKey:true})")
 try await run("tap('.shortcutOptions .tabs button:last-child')")
 try await run("checkTest(savedConfig().hold && savedConfig().shortcut==='Ctrl+Shift+J','shortcut autosave');tap('.keyRecorder')")
 try await run("window.failOnce=true;key('KeyK',{ctrlKey:true,shiftKey:true})")
 try await run("checkTest(savedConfig().shortcut==='Ctrl+Shift+J'&&document.querySelector('.shortcuts .warning'),'failed shortcut rollback');tap('.shortcuts .flat')")
 try await run("checkTest(document.querySelector('.keyHint').textContent.includes('J'),'save');key('Digit2',{metaKey:true})")
 try await check("models")
 try await run("Array.from(document.querySelectorAll('button')).find(n=>n.textContent.includes('从链接添加')).click()")
 try await run("tap('.modelSource .tabs button:nth-child(2)')")
 try await run("tap('.modelSource .exampleLinks button')")
 try await run("openPicker('.archiveChoice .choiceTrigger')")
 try await check("archive-picker")
 try await run("checkTest(document.querySelector('dialog[open] .modelMenu')&&options()==='0,1','archive menu in dialog');pick('1')")
 try await run("checkTest(document.querySelector('.modelSource .plan').textContent.includes('1.7B'),'archive choice');tap('.modelSource .sectionTitle button')")
 try await run("key('KeyF',{metaKey:true});checkTest(document.activeElement===document.querySelector('.librarySearch input'),'focus search');tap('.librarySearch .primary')")
 try await run("choose('.catalogForm .choiceTrigger','ms')")
 try await run("checkTest(document.querySelector('.catalogForm .choiceTrigger').textContent==='ModelScope','source filter');choose('.catalogForm .choiceTrigger','all')")
 try await run("tap('.catalogStart button')")
 try await run("checkTest(document.querySelectorAll('.catalogHits .modelRow').length===3,'grouping');openPicker('.modelSourceChoice .sourcePicker')")
 try await check("provider-picker")
 try await run("pick('abc5')")
 try await run("tap('.catalogHits summary')")
 try await check("discover")
 try await run("checkTest(document.querySelector('.hitDetail').textContent.includes('zengshuishui'),'choose');tap('.catalogHits .modelRow > button')")
 try await run("void progress(48)")
 try await check("downloading")
 try await run("finish()")
 try await check("finished")
 try await run("tap('.useDownload')")
 try await run("checkTest(document.querySelector('.catalogHits .chosen'),'apply');void state('writing')")
 try await run("checkTest(document.querySelector('.sideActivity'),'status');void state('idle');void result()")
 try await run("checkTest(document.querySelector('.catalogHits')&&document.querySelector('.unread'),'background completion');tap('nav button:first-child')")
 try await check("result")
 try await run("tap('.result .tabs button:last-child')")
 try await run("checkTest(document.querySelector('article').textContent.includes('嗯'),'original');tap('.copyResult')")
 try await check("original")
 win.setContentSize(NSSize(width:800,height:600))
 try await pause()
 try await check("compact")
 try await run("key('Comma',{metaKey:true})")
 try await run("tap('.skins button:last-child')")
 try await run("openPicker('.prefGroup .choiceTrigger')")
 try await run("checkTest(options()==='default,device/MacBook Pro','microphone duplicates');pick('device/MacBook Pro')")
 try await run("window.testMics=[];window.dispatchEvent(new Event('focus'))")
 try await run("checkTest(document.querySelector('.prefGroup .choiceTrigger').textContent.includes('未连接'),'disconnected microphone')")
 try await run("checkTest(savedConfig().device==='MacBook Pro','microphone change');choose('.prefGroup .choiceTrigger','default')")
 try await run("checkTest(savedConfig().device==='','system microphone');choose('.page-settings .choiceTrigger','en')")
 try await run("checkTest(savedConfig().theme==='night'&&savedConfig().uiLang==='en'&&!document.querySelector('header button'),'preferences autosaved')")
 try await run("tap('nav button:first-child')")
 try await check("night-result")
 try await run("tap('.keyHint')")
 try await check("night-shortcuts")
 try await run("tap('.shortcuts .flat');tap('[aria-label=\"Clear result\"]');void updated()")
 try await run("openPicker(writerMenu)")
 try await check("night-picker")
 try await run("pick('off')")
 try await check("usage-night")
 try await run("void state('recording')")
 try await run("checkTest(document.querySelector(speechMenu).disabled&&document.querySelector(writerMenu).disabled,'lock active models');void state('idle');void rawResult()")
 try await run("checkTest(document.querySelector('.result article').textContent==='Hi , world !'&&!document.querySelector('.result .tabs')&&!document.querySelector('.resultInfo').textContent.includes('Editing'),'no rewrite timing')")
 try await run("key('Digit6',{metaKey:true})")
 try await run("void populate()")
 try await check("history-night")
 try await run("openPicker('.historyToolbar .choiceTrigger')")
 try await check("night-retention")
 try await run("pick('30')")
 try await run("checkTest(savedConfig().historyDays===30,'retention extended');choose('.historyToolbar .choiceTrigger','7')")
 try await run("checkTest(savedConfig().historyDays===30,'requires confirmation');tap('.historyDialog .danger')")
 try await run("checkTest(savedConfig().historyDays===7,'confirmed retention')")
 print("passed")
}
Task { @MainActor in
 do{try await executeTests();exit(0)} catch {print(error);exit(1)}
}
app.run()
