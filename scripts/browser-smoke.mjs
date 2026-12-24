// Serve only the staged catalog. Install playwright-core into target/web-tools.
import {createRequire} from 'node:module';
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {resolve,extname,sep} from 'node:path';
import assert from 'node:assert/strict';
const tools = resolve('target/web-tools');
const {chromium} = createRequire(resolve(tools,'package.json'))('playwright-core');
const root = resolve(tools,'demo');
const server=createServer(async (req,res) => {
    try {
        const name=resolve(root,'.'+(req.url==='/'?'/index.html':req.url));
        if(!name.startsWith(root+sep)) throw Error();
        const data=await readFile(name);
        res.setHeader('Content-Type', ({'.html':'text/html','.js':'text/javascript','.wasm':'application/wasm','.css':'text/css','.ttf':'font/ttf'})[extname(name)] || 'application/octet-stream');
        res.end(data);
    } catch { res.writeHead(404);res.end(); }
});
await new Promise(done=>server.listen(0,'127.0.0.1',done));
let browser;
try {
    browser=await chromium.launch({channel:'chrome',headless:true});
    for(const deviceScaleFactor of [1,1.25]){
        const page=await browser.newPage({deviceScaleFactor,viewport:{width:1400,height:960},reducedMotion:'reduce'});
        const failures=[];
        page.on('pageerror',e=>{failures.push(e.message);console.error(e.message);});
        await page.addInitScript(()=>{
            const draw=CanvasRenderingContext2D.prototype.putImageData;
            window.paintLog=[];
            CanvasRenderingContext2D.prototype.putImageData=function(...args){
                window.paintLog.push(args.length===7?[args[5],args[6]]:[args[0].width,args[0].height]);
                return draw.apply(this,args);
            };
        });
        await page.goto('http://127.0.0.1:'+server.address().port);
        await page.waitForFunction(()=>window.paintLog.length>0,null,{timeout:10000});
        const canvas=page.locator('#sagui-root canvas');
        const pixels=()=>canvas.evaluate(c=>c.toDataURL());
        const paints=()=>page.evaluate(()=>window.paintLog.length);
        const choose=async name=>{
            await page.locator('.nav-btn').filter({hasText:name}).first().click();
            await canvas.scrollIntoViewIfNeeded();
            await page.waitForTimeout(450);
        };
        await choose(/^TextBox/);
        await canvas.click({position:{x:75,y:85}});
        assert.ok(await canvas.evaluate(c=>c===document.activeElement));
        const before=await pixels();
        await page.keyboard.press('Control+a');
        await page.keyboard.type('Ada');
        await page.waitForTimeout(200);
        assert.ok(before!==await pixels(),'typing should change the rendered field');
        await choose('Checkable tree');
        const tree=await pixels();
        await canvas.click({position:{x:59,y:84}});
        await page.waitForTimeout(250);
        assert.ok(tree!==await pixels(),'checking a tree item should change the canvas');
        await page.locator('#canvas-light-btn').click();
        await page.waitForTimeout(250);
        const count=await paints();
        await page.waitForTimeout(400);
        assert.equal(await paints(),count,'static catalog should go idle');
        const size=await canvas.evaluate(c=>[c.width,c.height]);
        assert.deepEqual(size,[680*deviceScaleFactor,320*deviceScaleFactor]);
        assert.deepEqual(failures,[]);
        const partial=await page.evaluate(([w,h])=>window.paintLog.some(([x,y])=>x<w||y<h),size);
        assert.ok(partial,'partial present should be exercised');
        console.log({deviceScaleFactor,size,count,partial});
        await page.close();
    }
} finally {
    await browser?.close();server.close();
}
