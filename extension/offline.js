"use strict";

const button = document.querySelector("button");
const alertBox = document.querySelector("[role=alert]");
const page = /^#([0-9a-f]{32})\/(7|4|9|10)$/.exec(location.hash);
if (page) {
    const ticket = page[1], art = Number(page[2]);
    const buttonLabel = button.firstChild;
    document.querySelector("main").classList.add("v" + art);
    illustrate(art, document.querySelector("canvas"));

    async function relay(action) {
        try {
            const reply = await chrome.runtime.sendMessage({type:"pokeafk.hub.offline", action, ticket, art});
            if (reply?.ok) return true;
        } catch {
            // The worker can restart while the tab is parked.
        }
        return false;
    }
    const ready = () => relay("ready");
    ready();
    setInterval(ready, 2000);
    button.addEventListener("click", async () => {
        button.disabled = true;
        button.setAttribute("aria-busy", "true");
        buttonLabel.nodeValue = "Voltando ao jogo…";
        alertBox.textContent = "";
        let navigating = false;
        let timeout;
        const pagehide = () => {
            navigating = true;
            clearTimeout(timeout);
        };
        window.addEventListener("pagehide", pagehide, {once:true});
        if (!await relay("manual")) {
            window.removeEventListener("pagehide", pagehide);
            if (navigating) return;
            button.disabled = false;
            button.removeAttribute("aria-busy");
            buttonLabel.nodeValue = "Voltar ao jogo";
            alertBox.textContent = "Não foi possível solicitar a volta. Tente novamente.";
            return;
        }
        if (navigating) return;
        timeout = setTimeout(() => {
            window.removeEventListener("pagehide", pagehide);
            button.disabled = false;
            button.removeAttribute("aria-busy");
            buttonLabel.nodeValue = "Voltar ao jogo";
            alertBox.textContent = "A volta ainda não foi confirmada. Você pode tentar novamente.";
        }, 45000);
    });
} else {
    button.disabled = true;
    alertBox.textContent = "Esta tela não está vinculada a uma conta.";
}

// Four original illustrations, drawn once per page.
function illustrate(id, canvas) {
  let seed = 12094 + id * 389
  const ctx = canvas.getContext('2d', {willReadFrequently:true})
  const W=480,H=246, {sin,cos,sqrt,PI,abs,floor,round,max,min}=Math
  const rand=()=> ((seed=Math.imul(seed,1664525)+1013904223>>>0)/4294967296)
  const r=(a,b)=>floor(a+rand()*(1+b-a)), pick=a=>a[r(0,a.length-1)]
  const rect=(x,y,w,h,c)=>{ctx.fillStyle=c;ctx.fillRect(round(x),round(y),round(w),round(h))}
  const dot=(x,y,c)=>rect(x,y,1,1,c)
  function line(x,y,a,b,c,d=1){
    const n=max(1,abs(a-x),abs(b-y))
    for(let i=0;i<=n;i++) rect(x+(a-x)*i/n,y+(b-y)*i/n,d,d,c)
  }
  function oval(x,y,a,b,c){
    for(let i=-b;i<=b;i++){const dx=round(a*sqrt(max(0,1-i*i/(b*b))))
      rect(x-dx,y+i,dx*2+1,1,c)}
  }
  function poly(c,...points){
    const ys=points.filter((_,i)=>i%2)
    for(let y=floor(min(...ys));y<=max(...ys);y++){
      let xs=[]
      for(let i=0,j=points.length-2;i<points.length;j=i,i+=2){
        const a=points[i+1],b=points[j+1]
        if((a<=y&&b>y)||(b<=y&&a>y))xs.push(round(points[i]+(points[j]-points[i])*(y-a)/(b-a)))
      }
      xs.sort((a,b)=>a-b)
      for(let i=0;i<xs.length;i+=2)rect(xs[i],y,xs[i+1]-xs[i]+1,1,c)
    }
  }
  function mix(a,b,t){
    return '#'+[1,3,5].map(i=>round(parseInt(a.substr(i,2),16)*(1-t)+parseInt(b.substr(i,2),16)*t).toString(16).padStart(2,'0')).join('')
  }
  function sky(colors,h=H,y=0,x=0,w=W) {
    for(let j=0;j<h;j++){
      const pos=(colors.length-1)*j/h,k=floor(pos),q=floor((pos-k)*16)/16
      rect(x,y+j,w,1,mix(colors[k],colors[k+1],q))
      if((pos-k)-q>.049)for(let i=x+j%2;i<x+w;i+=2)dot(i,y+j,mix(colors[k],colors[k+1],q+1/16))
    }
  }
  function halo(x,y,a,b,col,strength=.5){
    for(let z=14;z;z--){ctx.globalAlpha=(15-z)*strength/80;oval(x,y,round(a*z/14),max(1,round(b*z/14)),col)}
    ctx.globalAlpha=1
  }
  function star(x,y,c,s=2){rect(x-s,y,s*2+1,1,c);rect(x,y-s,1,s*2+1,c);if(s>2)rect(x-1,y-1,3,3,c)}
  function stars(x,y,w,h,n){
    for(let i=0;i<n;i++){
      const a=r(x,x+w),b=r(y,y+h),c=pick(['#859bc6','#d9e9fb','#ffeeac','#767ee8','#71989f'])
      if(i%26===0)star(a,b,c,r(1,2));else dot(a,b,c)
    }
  }
  function cloud(x,y,w,h,lo,hi){
    for(let i=0;i<14;i++){
      let z=r(-w,w),a=r(2,round(w*.48)),b=max(1,round((1-abs(z/w))*r(2,h)))
      oval(x+z,y-b,a,b,hi);oval(x+z,y-b+2,a,max(1,b-1),lo)
    }
    rect(x-w,y,w*2,3,lo)
    for(let i=0;i<8;i++)rect(x+r(-w-18,w+7),y+r(3,7),r(3,19),1,lo)
  }
  function bird(x,y,c,d=1){for(const sign of [-1,1]){line(x,y,x+sign*2*d,y-2*d,c,d);line(x+sign*2*d,y-2*d,x+sign*4*d,y-2*d,c,d)}}
  function ridge(base,height,c,phase=0,bottom=H){
    let noise=0
    for(let x=0;x<W;x++){
      noise=noise*.84+(rand()-.5)*2.7
      let y=round(base+height*(sin(x/36+phase)*.59+cos(x/14+phase*3)*.25+sin(x/6+phase)*.12)+noise)
      if(y<bottom)rect(x,y,1,bottom-y,c)
    }
  }
  function pine(x,y,h,c,light=c){
    const w=h*.22
    rect(x-h*.026,y-h,h*.052+1,h,c)
    for(let i=0;i<h*.86;i++){
      let dx=round((i/h*.65+.09+(i%(h/5))/(h/5)*.36)*w*(.58+rand()*.55))
      rect(x-dx,y-h+i,dx*2+1,1,c)
      if(i%3===0)line(x-dx,y-h+i,x-round(dx*.32),y-h+i-2,light)
      if(i%4===0)line(x+dx,y-h+i,x,y-h+i-4,c)
    }
  }
  function woods(y,h,c,light=c,start=0,end=W){
    for(let x=start;x<end;x+=r(3,7)) pine(x,y+r(-3,3),r(h*.35,h),c,light)
  }
  function water(y,colors,x,light){
    sky(colors,H-y,y)
    for(let i=0;i<1000;i++){
      let a=r(0,W),b=r(y,H),len=r(1,9),lit=abs(a-x)<r(5,12+(b-y)*.6)
      ctx.globalAlpha=lit?rand()*.65+.3:rand()*.55
      rect(a,b,len,1,lit?light:pick(colors))
    }
    ctx.globalAlpha=1
  }
  function bank(y,c,top,flower,start=0,end=W,amp=6){
    for(let x=start;x<end;x++){
      let a=round(y+sin(x/24)*amp+cos(x/10)*amp*.39+rand()*2)
      if(a>=H)continue
      rect(x,a,1,H-a,c);line(x,a+1,x+r(-2,2),a-r(1,5),pick([c,top]))
      if(rand()<.08){let b=a-r(4,9);line(x,b,x,a,top);rect(x-1,b,3,1,flower);rect(x,b-1,1,3,flower);dot(x,b,'#ffe68c')}
    }
  }
  function leafy(x,y,a,b,colors,n=95){
    for(let i=0;i<n;i++){
      let t=rand()*PI*2,k=sqrt(rand()),u=round(x+cos(t)*a*k),v=round(y+sin(t)*b*k),s=r(2,6)
      const color=pick(colors)
      oval(u,v,s,round(s*.7),color)
      for(let j=0;j<4;j++)rect(u+r(-s,s),v+r(-s,s),r(1,4),r(1,2),color)
    }
  }
  const night='#101725'
  if(id===4){
    sky(['#091b29','#103844','#286567','#377475'],213);water(196,['#347d7c','#155161','#0c2236'],240,'#88dcc9')
    for(let side of [0,1]){
      ctx.save()
      if(side){ctx.translate(W,0);ctx.scale(-1,1)}
      for(let layer=0;layer<3;layer++){
        let trunk=['#17464c','#0b313b','#091e2b'][layer]
        for(let j=0;j<4;j++){
          let x=r(0,125-layer*26),w=5+layer*5,k=x+r(-20,27)
          poly(trunk,x-w*3,219,x-w,164,k-w,0,k+w,0,x+w,165,x+w*3,219)
          for(let i=0;i<4;i++)line(k,r(64,116),k+r(-54,54),r(10,45),trunk,r(3,8))
          for(let i=0;i<7;i++)rect(x+r(-w,w),r(110,164),1,r(9,36),'#09212c88')
        }
      }
      for(let i=0;i<9;i++){
        let x=r(30,151),y=r(0,51)
        line(x,0,x,y+22,'#164440')
        for(let a=2;a<y+22;a+=5)rect(x+r(-2,0),a,3,2,'#31866c')
      }
      for(let i=0;i<9;i++){let x=r(0,197);leafy(x,44-x*.3,32,13,['#195649','#0a3436','#237056'],42)}
      for(let i=0;i<8;i++){let x=r(0,191);leafy(x,20-x*.22,41,24,['#0b202c','#0c2a30','#0b1b2c'],50)}
      for(let i=0;i<7;i++)leafy(i*20,192+i*4,29,19,['#10504d','#0d3c40','#217160'],50)
      poly('#0b2630',0,173,67,190,109,206,144,213,195,246,0,246)
      for(let i=0;i<140;i++){
        let x=r(0,157),y=round(184+x*.37+rand()*24)
        line(x,y,x+r(-7,7),y-r(5,16),pick(['#0f544d','#14816c','#48ad78']))
        if(i%8===0){oval(x,y-5,3,2,'#60eed7');rect(x,y-4,1,5,'#94d4a8')}
      }
      for(let i=0;i<57;i++){
        let x=r(2,139),y=r(45,203)
        if(i%4===0){halo(x,y,7,7,'#bbff45',.7);star(x,y,'#f6ff9f',1)}else dot(x,y,'#caff6a')
      }
      ctx.restore()
    }
    for(let x=0;x<W;x++){ctx.globalAlpha=.84*max(0,min(1,(142-abs(x-240))/57));rect(x,0,1,197,'#0a1b26')}
    ctx.globalAlpha=1;halo(240,35,45,31,'#658e8c',.5);oval(240,35,13,13,'#ffedad');oval(245,31,12,12,'#18303b')
    star(250,32,'#fff4bb',2);stars(188,9,100,35,21)
    for(let i=0;i<21;i++){let x=r(130,360),y=r(210,246);oval(x,y,r(3,9),2,pick(['#106565','#359d85','#1f786e']));if(i%5===0)oval(x,y-2,2,1,'#ffbfba')}
  }
  if(id===7){
    rect(0,0,W,H,'#0c101f');stars(2,2,476,241,366)
    for(let i=0;i<1230;i++){
      let x=r(205,500),y=230-(x-205)*.74+r(-39,39)+r(-25,25)
      dot(x,y,pick(['#453969','#56457c','#5162b5','#9bbbe9']))
    }
    for(let x of [272,312,450,414]){let y=r(6,65);line(x,y,x-22,y+12,'#8287ac');line(x-20,y+11,x-25,y+14,'#f7dcaa')}
    halo(359,125,119,117,'#473da1',.8)
    function rings(near){
      for(let d=95;d<141;d++){
        if((d>=110&&d<116)||d===124||d===131||d===132||d===136)continue
        const c=pick(near?['#baa0e9','#feceb3','#ffd696','#f8a291']:['#5d5798','#816eaa','#b484ad'])
        for(let i=0;i<=510;i++){
          const t=PI*i/510+(near?0:PI),a=cos(t)*d,b=sin(t)*d*.205
          rect(360+a*.89+b*.45,124-a*.45+b*.89,2,1,c)
        }
      }
    }
    rings(false)
    for(let j=-83;j<=83;j++){
      let dx=round(sqrt(83*83-j*j)),k=j+83
      for(let i=-dx;i<=dx;i++){
        let lat=round(j+.002*i*i+.09*i+sin(i/12+j/9)*1.4)
        let z=sin(lat/7)+cos(lat/3)*.35+sin(lat/1.8)*.26+rand()*.1
        let c=['#5142a5','#7059c4','#9468cc','#bd85e1','#df98d4'][max(0,min(4,floor(2+z*1.55)))]
        let l=i*.65+j*.75+.1*dx
        if(l>2)c=mix(c,'#191b4a',min(.92,(floor(l/5)+1)/7))
        if(i*i+j*j>81*81&&l<5)c='#ffdcac'
        dot(360+i,124+j,c)
      }
    }
    rings(true)
    for(let [x,y,s] of [[280,51,12],[446,185,17],[269,213,5]]){
      oval(x,y,s,s,'#ffe2b2');oval(x+2,y+2,s-1,s-1,'#a76788');oval(x+3,y+3,s-2,s-2,'#513965')
    }
    for(let x=0;x<261;x++){ctx.globalAlpha=min(1,(261-x)/62);rect(x,45,1,166,'#0c101f')}ctx.globalAlpha=1
    for(let p of [[248,85],[445,30],[393,222],[468,152],[207,29]])star(...p,'#fff1db',3)
  }
  if(id===9){
    sky(['#ffdf9a','#ffdfa0','#ffc573','#fa965e'],217)
    oval(351,106,74,74,'#f97740')
    for(let i=0;i<7;i++){
      let x=r(263,471),y=r(43,138)
      rect(x,y,r(10,44),1,'#ffedb0');rect(x+11,y-2,r(3,23),2,'#ffedb0')
    }
    for(let p of [[295,77],[303,69],[315,75],[328,56],[401,92],[412,96]])bird(...p,'#6b3432')
    for(let [x,y,h] of [[282,192,61],[319,196,93],[429,185,89],[372,216,76]]){
      poly('#e5784d',x-h,y,x-h*.32,y-h*.6,x,y-h,x+h*.23,y-h*.65,x+h,y)
      poly('#bd5142',x,y-h,x+h*.23,y-h*.65,x+h,y,x+21,y,x+10,y-h*.44,x+18,y-h*.53)
      poly('#ffe498',x-h*.27,y-h*.68,x,y-h,x+h*.2,y-h*.68,x+6,y-h*.8,x,y-h*.75,x-5,y-h*.82)
    }
    rect(231,176,249,74,'#f09150')
    for(let i=0;i<23;i++)rect(r(232,450),r(157,190),r(6,47),r(1,3),'#ffb15c')
    ridge(207,19,'#bd4f38',0);ridge(222,17,'#872e36',3);ridge(237,16,'#421d30',8)
    for(let x=0;x<280;x++)for(let y=88;y<207;y++){
      ctx.globalAlpha=min(1,(280-x)/53)*min(1,(y-88)/50,(207-y)/36)
      dot(x,y,'#ffdb92')
    }
    ctx.globalAlpha=1
    const ink='#301e2e'
    // Timber lookout with tiled curved eaves.
    for(let i=0;i<4;i++){
      let y=162-i*20,w=28-i*4
      rect(386-w+10,y,2*w-20,21,ink)
      for(let k=389-w+11;k<386+w-14;k+=6)rect(k,y+6,3,8,'#ff9755')
      poly(ink,386-w-5,y-4,386-w+6,y-3,386,y-17,386+w-5,y-3,386+w+5,y-4,386+w-1,y+2,386-w,y+2)
      rect(386-w+2,y+2,w*2-3,1,'#b44231')
    }
    line(386,69,386,95,ink);rect(384,83,5,4,ink)
    poly(ink,306,218,349,195,359,183,405,179,464,162,480,161,480,246,310,246)
    for(let x=311;x<451;x+=6)rect(x,198-(x-311)*.2,2,10,ink)
    line(312,197,446,170,ink,2)
    poly(ink,460,181,466,124,449,74,413,53,389,51,426,47,457,62,464,87,478,83,480,68,480,213)
    for(let [x,y,w,h] of [[413,42,27,7],[463,47,23,15],[451,83,18,6],[470,12,48,18],[371,26,21,5],[439,24,28,20]])leafy(x,y,w,h,[ink,'#552034','#8e3431'],58)
    for(let i=0;i<65;i++)rect(r(316,478),r(7,125),2,1,pick(['#eb5e31','#983c34']))
    bank(239,ink,'#632733','#ffb349',0,480,7)
  }
  if(id===10){
    const bg='#191d22'
    rect(0,0,W,H,bg)
    for(let j=0;j<2;j++){
      ctx.save();if(j){ctx.translate(W,0);ctx.scale(-1,1)}
      for(let i=0;i<4;i++){
        for(let x=0;x<112;x++){
          let y=round(60+i*35+25*sin(x/34)+x*1.1)
          rect(x,y,1,H-y,['#202a30','#23333a','#254244','#183337'][i])
        }
      }
      for(let x of [1,26,49,68,87,114])pine(x,250,round(201-x*1.3)+r(-15,15),'#0e2129','#2a4748')
      bank(231,'#101d24','#40654f','#ffee98',0,140,16)
      for(let i=0;i<36;i++)dot(r(16,124),r(71,239),'#8fa654')
      ctx.restore()
    }
    // A sleepy little horned owl roosting on a mossy branch.
    const ink='#0b1018',dark='#68403c',tan='#c27541',gold='#f6b755',milk='#ffe9b5'
    line(195,81,283,79,ink,5);line(205,81,256,82,'#7f5943',2);line(256,81,291,75,'#775037',2)
    for(let [x,y,a] of [[198,78,-1],[208,76,-1],[216,84,-1],[275,80,1],[285,76,1],[269,80,1]]){
      line(x,y,x+a*9,y-6,'#6c9443',2)
      poly('#91ba49',x,y,x+3*a,y-7,x+11*a,y-9,x+9*a,y-3)
      line(x,y,x+8*a,y-6,'#cae961')
    }
    for(let [x,y,w,h,c] of [[240,61,26,21,ink],[240,60,24,20,dark],[240,61,19,18,tan],[240,61,16,18,milk]])oval(x,y,w,h,c)
    for(let i=-1;i<2;i++)for(let k=0;k<2;k++){
      let x=239+i*7+k*2,y=66+k*6
      line(x-2,y,x,y+2,gold);line(x,y+2,x+2,y,gold)
    }
    for(const d of [-1,1]){
      oval(240+d*21,63,6,12,ink);oval(240+d*21,62,5,11,tan)
      oval(240+d*23,65,3,8,dark);line(240+d*19,59,240+d*22,66,gold)
      for(let i=0;i<3;i++)rect(240+d*(6+3*i),78,2,5,gold)
      poly(ink,240+29*d,21,240+12*d,31,240+26*d,44)
      poly(tan,240+27*d,25,240+15*d,32,240+25*d,40)
    }
    oval(240,44,29,21,ink);oval(240,44,27,19,tan)
    poly(gold,217,34,220,29,232,26,249,26,260,30,264,37,240,44)
    for(let d of [-1,1]){
      let x=240+d*11
      oval(x,46,13,13,dark);oval(x,47,12,12,milk)
      line(x-6,45,x-3,48,ink,2);line(x-3,48,x+2,48,ink,2);line(x+2,48,x+5,45,ink,2)
      rect(x+d*5-2,52,5,2,'#f49f66')
      line(240,41,240+d*20,31,tan,2);line(240+d*20,31,240+d*26,26,tan,2)
    }
    poly('#a9462a',236,48,244,48,240,55);poly('#f19826',237,48,243,48,240,52)
    for(let p of [[194,41],[278,30],[292,53],[201,61],[223,18]])star(...p,'#ffe7a2',2)
    for(let i=0;i<41;i++)dot(r(169,308),r(15,88),'#e8f8bc82')
  }
}
