"use strict";

(() => {
    const css = `
*{box-sizing:border-box}
:host{
  all:initial!important;position:fixed!important;inset:0!important;z-index:2147483647!important;pointer-events:none!important;overflow:clip!important;
  --lime:#c9ff47;--lime-hover:#d9f58b;--ink:#eff0f2;--quiet:#b9bec8;--edge:#50545d;
  --menu:#202228;--raised:#2b2e34;--hover:#363a42;--stroke:#090a0c;
  --control-white:#ececee;--control-white-hover:#fff;--control-text:#18191c;
  --drawer-width:218px;--drawer-motion:160ms;--picker-motion:120ms;
  --handle-width:39px;
  font:500 13px "Hub Tektur",system-ui,sans-serif!important;color:var(--ink)!important;color-scheme:dark
}
:host([hidden]),[hidden]{display:none!important}
button,input,summary{font:inherit}
button,summary{cursor:pointer}
button:disabled{opacity:.55;cursor:default}
:focus-visible{outline:1px solid var(--lime);outline-offset:2px}
.cut-control,.error-toast{
  --cut-corner:polygon(0 0,calc(100% - var(--corner-size,5px)) 0,100% var(--corner-size,5px),100% 100%,0 100%)
}
.cut-control{
  position:relative;isolation:isolate;clip-path:var(--cut-corner);background:var(--stroke);border:0
}
.cut-control::before{
  content:"";position:absolute;z-index:-1;inset:1px;clip-path:var(--cut-corner);background:var(--fill)
}
.cut-control:focus-visible{outline:0}
.cut-control:focus-visible::before{box-shadow:inset 0 0 0 1px currentColor}
.restock-surface{
  --drawer-padding:6px;
  position:absolute;inset:0 0 0 auto;width:min(100%,calc(var(--drawer-width) + var(--handle-width)))
}
.restock-surface.left{inset:0 auto 0 0;--drawer-closed-x:-100%}
.handle-track{
  position:absolute;z-index:3;inset:0 var(--handle-offset,0px) 0 auto;
  width:var(--handle-width);pointer-events:none
}
.handle-track:has(+.drawer.open){--handle-offset:calc(100% - var(--handle-width))}
.restock-surface.left .handle-track{
  inset:0 auto 0 var(--handle-offset,0px);transform:scaleX(-1)
}
.handle-rail,.handle-track::after{position:absolute;right:0;background:var(--lime)}
.handle-rail{inset-block:0;width:3px}
.handle-track::after{
  content:"";top:50%;translate:0 -50%;width:36px;height:52px;
  clip-path:polygon(0 34%,72% 34%,100% 0,100% 100%,72% 66%,0 66%)
}
.handle{
  --cut-corner:polygon(0 23%,7px 0,100% 0,100% 100%,7px 100%,0 77%);
  position:absolute;z-index:1;top:50%;right:0;translate:0 -50%;width:100%;height:34px;padding:0;
  background:var(--fill);
  display:grid;place-items:center;pointer-events:auto
}
.handle-track:has(+.drawer.open) .handle-icon{rotate:180deg}
.handle-icon{display:block;width:16px;height:16px}
.drawer{
  --field-height:26px;--field-font:12px;--quantity-width:56px;
  position:absolute;z-index:2;inset:0 0 0 var(--handle-width);display:flex;flex-direction:column;
  gap:6px;padding:var(--drawer-padding);
  background:var(--menu);border-left:1px solid var(--edge);box-shadow:-7px 0 13px #0005;
  visibility:hidden;translate:var(--drawer-closed-x,100%) 0;pointer-events:none;overflow:hidden;
  transition:translate var(--drawer-motion) ease-out,visibility 0s var(--drawer-motion)
}
.drawer-page,.choices,.auto-confirm{scrollbar-width:none}
.restock-surface.left .drawer{
  inset:0 var(--handle-width) 0 0;border-left:0;border-right:1px solid var(--edge);box-shadow:7px 0 13px #0005
}
.drawer.open{visibility:visible;translate:0 0;pointer-events:auto;transition-delay:0s}
.drawer.building{transition:none}
.drawer.building>*{interactivity:inert}
.t-gen{
  z-index:2;
  --gen-line:color-mix(in srgb,var(--lime) 42%,var(--menu));
  --gen-strong:color-mix(in srgb,var(--lime) 58%,var(--menu));
  --gen-ink:color-mix(in srgb,var(--gen-strong) 18%,transparent);
  --gen-surface:var(--menu);--gen-font:"Hub Mono",monospace
}
@media (prefers-reduced-motion:reduce){:host{--drawer-motion:0ms;--picker-motion:0ms}}
.drawer-head{
  --header-control-height:31px;
  position:relative;display:flex;align-items:center;gap:8px;flex:none;
  margin:calc(-1 * var(--drawer-padding)) calc(-1 * var(--drawer-padding)) 0;padding:0 8px 6px 0;
  background:var(--raised)
}
.drawer-head::after{
  content:"";position:absolute;inset:auto 0 0;height:5px;border-block:1px solid var(--stroke);
  background:repeating-linear-gradient(135deg,#a9ba75 0 2px,#35402a 2px 5px)
}
.timing{
  display:flex;flex:none;align-items:center;gap:1px;min-height:var(--header-control-height);padding:0 5px;
  border:1px solid #c2c4ca;border-radius:2px;background:var(--control-white);color:var(--control-text)
}
.clock-hint{display:grid;place-items:center;width:25px;height:25px;font-size:25px;line-height:1;cursor:help}
.clock{display:block;width:25px;height:25px}
.fields{display:grid;gap:6px}
.field{min-width:0;display:grid;grid-template-columns:minmax(0,1fr) var(--quantity-width);align-items:center;gap:2px 4px}
.field-label{grid-column:1;grid-row:1;font-size:var(--field-font);font-weight:650;color:var(--quiet);letter-spacing:.02em}
.quantity-label{grid-column:2;text-align:center}
.field .quantity{grid-column:2;grid-row:2}
.field .picker{grid-column:1;grid-row:2}
.quantity-presets{
  grid-column:1 / -1;grid-row:3;display:grid;grid-template-columns:.9fr 1fr 1.25fr 1.25fr 1fr;
  gap:3px;margin:2px 0 3px;padding-bottom:3px;border-bottom:1px solid #606864
}
.quantity-presets button{
  position:relative;min-width:0;min-height:21px;padding:0 1px;border:0;
  background:#24272c;color:var(--ink);
  font:700 11px/1 "Hub Tektur",system-ui,sans-serif;font-variant-numeric:tabular-nums
}
.quantity-presets button:enabled:hover{color:var(--lime)}
.quantity-presets button[aria-pressed=true]{background:#38462a;color:#e1ff9b}
.quantity-presets button[aria-pressed=true]::after{
  content:"";position:absolute;bottom:-4px;left:calc(50% - 4px);width:8px;height:5px;
  background:var(--lime);clip-path:polygon(50% 0,100% 100%,0 100%)
}
.quantity-presets button:focus-visible{outline-offset:-1px}
.fixed-item{
  grid-column:1;grid-row:2;min-height:var(--field-height);padding:0 5px;
  display:flex;align-items:center;gap:4px;font-size:var(--field-font);font-weight:600;
  border:1px solid var(--edge);border-radius:5px 0 0 0;background:var(--raised);color:var(--ink)
}
.picker{position:relative;min-width:0;font-weight:600;font-size:var(--field-font,11px);z-index:0;transition:z-index 0s var(--picker-motion)}
.picker[inert],.drawer input[data-field]:disabled{opacity:.55}
.picker[open]{z-index:4;transition-delay:0s}
.picker::details-content{content-visibility:visible}
.picker>summary{
  display:grid;grid-template-columns:var(--field-arrow-width,22px) minmax(0,1fr);align-items:stretch;min-height:var(--field-height,26px);
  border:1px solid var(--edge);border-radius:5px 0 0 0;background:var(--raised);color:var(--ink);list-style:none
}
.picker>summary::-webkit-details-marker{display:none}
.picker>summary:hover,.picker[open]>summary{border-color:var(--lime)}
.selected,.choice{display:flex;align-items:center;gap:5px;min-width:0}
.selected{padding:0 6px}
.drawer .picker{--field-arrow-width:22px}
.drawer .selected{padding:0 4px}
.drawer .selected,.drawer .choice{gap:4px}
.selected span,.choice span{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.sprite{flex:none;width:13px;height:13px;object-fit:contain;image-rendering:pixelated}
.sprite.afk{padding:2px;image-rendering:auto}
.arrow{display:grid;place-items:center;border-right:1px solid var(--edge);border-radius:4px 0 0 0;background:var(--menu);color:var(--lime)}
.arrow::after{content:"";width:8px;height:5px;background:currentColor;clip-path:polygon(0 0,100% 0,50% 100%)}
.picker[open] .arrow::after{rotate:180deg}
.picker>summary:hover .arrow,.picker[open] .arrow{background:var(--hover)}
.choices{
  position:absolute;z-index:5;inset:auto 0 auto;top:calc(100% + 3px);margin:0;padding:4px;
  background:var(--menu);color:var(--ink);border:1px solid var(--edge);border-radius:0 0 5px 0;
  opacity:0;translate:0 -4px;visibility:hidden;interactivity:inert;pointer-events:none;
  transition:opacity var(--picker-motion) ease-out,translate var(--picker-motion) ease-out,visibility 0s var(--picker-motion)
}
.picker[open] .choices{opacity:1;translate:0 0;visibility:visible;interactivity:auto;pointer-events:auto;transition-delay:0s}
.choice{width:100%;min-height:22px;padding:3px;text-align:left;background:transparent;color:inherit;border:0;border-radius:0}
.drawer .choice{min-height:23px;padding:2px 3px}
.choice::before,.choice::after{
  content:"";width:1px;height:1px;flex:none;margin-inline-end:6px;visibility:hidden;
  box-shadow:0 -2px currentColor,3px -2px currentColor,
    1px -1px currentColor,4px -1px currentColor,2px 0 currentColor,5px 0 currentColor,
    1px 1px currentColor,4px 1px currentColor,0 2px currentColor,3px 2px currentColor
}
.choice::after{margin-inline-start:auto;transform:translateX(5px) scaleX(-1)}
.choice[aria-selected=true]::before,.choice[aria-selected=true]::after{visibility:visible}
.choice + .choice{border-top:1px solid var(--raised)}
.choice:hover{background:var(--hover)}
.choice[aria-selected=true]{background:var(--lime);color:#171c10}
.choice:focus-visible{outline-offset:-1px;outline-color:#e7edda}
.choice[aria-selected=true]:focus-visible{outline-color:#36451c}
.quantity{
  width:100%;min-width:0;min-height:var(--field-height);padding:0 3px;text-align:center;font:600 var(--field-font) "Hub Mono",monospace;
  border:1px solid #c2c4ca;border-radius:2px;background:var(--control-white);color:var(--control-text);appearance:textfield
}
.quantity::-webkit-inner-spin-button,.quantity::-webkit-outer-spin-button{appearance:none;margin:0}
.quantity:focus{
  background:var(--control-white-hover);border-color:#5e626b;outline:1px solid #c4c8d1;outline-offset:1px
}
.quantity::selection{background:#c9cdd6;color:var(--control-text)}
.timing .quantity{width:calc(3ch + 2px);padding:0 2px 0 0;border:0;background:transparent;outline:0;text-align:right}
.timing:focus-within{background:var(--control-white-hover);outline:1px solid #c4c8d1;outline-offset:1px}
.actions{
  position:relative;flex:none;display:grid;grid-template-columns:1fr 1fr;gap:5px
}
.pause-note{grid-column:1 / -1;margin:0;color:var(--quiet);font:500 11px/1.3 system-ui,sans-serif}
.action-tip{position:relative;min-width:0}
.action{
  width:100%;min-height:var(--field-height);--fill:var(--raised);color:var(--ink);
  display:flex;align-items:center;justify-content:center;gap:4px;font-size:var(--field-font);font-weight:700;padding:0 6px
}
.handle,.check{color:#171b0c}
.handle-track,.check{--fill:var(--lime)}
.handle-track:has(>.handle:hover),.check:hover,.drawer-side:enabled:hover{--fill:var(--lime-hover)}
.handle-track:has(>.handle:active),.check:active{--fill:#adc96e}
.auto{--stroke:var(--edge)}
.auto::before{
  --inner-corner:calc(var(--corner-size,5px) - .6px);
  clip-path:polygon(0 0,calc(100% - var(--inner-corner)) 0,100% var(--inner-corner),100% 100%,0 100%)
}
.auto:focus-visible{--stroke:var(--lime)}
.auto[aria-pressed=true]:not([data-paused]){--fill:var(--control-white);color:var(--control-text)}
.auto:hover{--fill:var(--control-white-hover);color:var(--control-text)}
.auto:active{--fill:#cfd0d4;color:var(--control-text)}
.auto-confirm{
  position:fixed;inset:0;margin:auto;width:min(330px,calc(100% - 20px));max-height:calc(100% - 20px);
  padding:14px;color:var(--ink);background:var(--menu);border:1px solid var(--edge);
  border-top:3px solid var(--lime);box-shadow:0 10px 32px #0009;pointer-events:auto;overflow:auto
}
.auto-confirm::backdrop{background:#121318b8;pointer-events:auto}
.auto-confirm header{display:flex;justify-content:space-between;gap:10px;align-items:start}
.auto-confirm h2{font-size:16px;margin:0}
.auto-confirm p{margin:8px 0;line-height:1.4;overflow-wrap:anywhere}
.auto-confirm .confirm-account{color:var(--lime);font-weight:700}
.confirm-copy{display:grid;gap:7px}
.confirm-copy :is(p,ul,dl,dd){margin:0}
.confirm-copy h3{margin:0 0 3px;font-size:11px;line-height:1.27}
.confirm-copy strong{font-weight:750}
.confirm-number,.protect-fixed b{color:var(--lime);font-weight:750;font-variant-numeric:tabular-nums;white-space:nowrap}
.confirm-goals{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(75px,100%),1fr));gap:6px}
.confirm-goals>div{border-top:1px solid var(--edge);padding-top:4px}
.confirm-goals dt{font-size:10px;overflow-wrap:anywhere}
.confirm-goals dd{font-size:16px;line-height:1.15}
.confirm-defaults{list-style:none;padding:0;font-size:11px;line-height:1.27}
.confirm-defaults li{position:relative;padding-left:12px}
.confirm-defaults li::before{content:"";position:absolute;left:2px;top:.58em;width:3px;height:3px;background:var(--quiet)}
.confirm-iv{display:grid;grid-template-columns:minmax(0,1fr) auto;font-size:11px}
.confirm-iv :is(dt,dd){padding:3px 0;border-bottom:1px solid #3a3f47}
.confirm-iv dd{text-align:right}
.auto-confirm .confirm-warning{color:var(--quiet)}
.confirm-copy .confirm-warning{font-size:11px}
@media(max-width:340px){.confirm-copy{gap:5px}}
.auto-confirm footer{display:flex;flex-wrap:wrap;justify-content:flex-end;gap:6px;margin-top:12px}
.auto-confirm button{min-height:30px;padding:4px 9px;color:var(--ink);background:var(--raised);border:1px solid var(--edge)}
.auto-confirm button:hover{background:var(--hover)}
.auto-confirm .confirm-start{background:var(--lime);color:var(--control-text)}
.auto-confirm .confirm-start:hover{background:var(--lime-hover)}
.tip{
  position:absolute;z-index:6;width:max-content;overflow-wrap:anywhere;
  padding:5px 7px;font-size:12px;line-height:1.3;color:var(--ink);background:var(--menu);
  border:1px solid var(--edge);border-radius:3px;pointer-events:none
}

.ball .choices{max-height:min(184px,45vh);overflow:auto}
.potion .choices{max-height:min(116px,33vh);overflow:auto}
.section-tabs{display:flex;flex:1;min-width:0;isolation:isolate}
.section-tab{
  --fill:var(--menu);flex:1 1 auto;min-width:0;min-height:var(--header-control-height);padding:0 4px;
  color:var(--quiet);font-size:13px;font-weight:650;letter-spacing:.02em;white-space:nowrap
}
.section-tab + .section-tab{margin-left:-2px}
.section-tab:hover{--fill:var(--hover);color:var(--ink)}
.section-tab[aria-selected=true]{--fill:var(--lime);color:#171b0c;z-index:1}
.drawer-page{
  display:flex;flex:1;min-height:0;flex-direction:column;gap:6px;
  margin-inline:-3px;padding:0 3px 3px;overflow:hidden auto;overscroll-behavior-y:contain
}
.sale-group{display:grid;gap:5px;font-size:var(--field-font)}
.sale-group>header{margin-bottom:6px}
.section-title{margin:6px 0 2px;color:var(--ink);font-size:17px;line-height:1.2;font-weight:680;letter-spacing:.06em;text-transform:uppercase}
.section-heading{display:flex;align-items:center;justify-content:space-between;gap:4px}
.drawer-side{
  --corner-size:4px;--fill:var(--raised);display:grid;place-items:center;
  flex:none;width:25px;height:25px;padding:0;color:var(--lime)
}
.drawer-side:enabled:hover{color:#171b0c}
.drawer-side svg{width:15px;height:15px}
.section-note{margin:0 0 2px;color:var(--quiet);font-size:var(--field-font);line-height:1.3}
.section-divider{
  flex:none;height:6px;margin:3px 0;color:#a9ba75;
  background:
    linear-gradient(45deg,transparent 40%,currentColor 44% 56%,transparent 60%) left / 6px 6px repeat-x,
    linear-gradient(-45deg,transparent 40%,currentColor 44% 56%,transparent 60%) left / 6px 6px repeat-x;
  mask-image:repeating-linear-gradient(90deg,
    #0008 0 6px,transparent 6px 12px,#000b 12px 18px,transparent 18px 24px,
    #000 24px 30px,transparent 30px 36px,#000a 36px 42px,transparent 42px 48px)
}
.protection{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:5px;container-type:inline-size}
.protect-fixed{
  grid-column:1/-1;margin:0 0 3px;color:var(--quiet);font-size:clamp(8px,5.25cqi,11px);white-space:nowrap
}
.protect-fixed strong{color:var(--ink);font-weight:650}
.protect-option{display:grid;align-content:start;gap:3px;min-width:0}
.protect{gap:3px;padding:0 3px}
.protect .sprite{width:11px;height:12px}
.protect:hover{--fill:var(--hover)}
.protect[data-protect-tier]{font-family:"Hub Mono",monospace}
.protect[data-protect-tier="0"]{--selected-fill:linear-gradient(120deg,#fff8d6,#ffe07a 40%,#ffc53a 70%,#ffe9a0);--selected-ink:#6e3f00}
.protect[data-protect-tier="1"]{--selected-fill:linear-gradient(135deg,#c8a3ff,#ae81e8 54%,#9d72d2);--selected-ink:#28143f;--sheen:#fff1}
.protect[aria-pressed=true]{--fill:var(--selected-fill);color:var(--selected-ink)}
.protect[aria-pressed=true]::after{
  content:"";position:absolute;inset:1px;z-index:-1;pointer-events:none;clip-path:inherit;
  background:linear-gradient(105deg,transparent 40%,var(--sheen,#fff7) 50%,transparent 60%) 0 0 / 250% 100%;
  animation:protect-shine 4s ease-in-out infinite
}
@keyframes protect-shine{0%,15%{background-position:100% 0}55%,100%{background-position:0 0}}
@media (prefers-reduced-motion:reduce){.protect[aria-pressed=true]::after{animation:none;background-position:50% 0}}
.minimum{position:relative;display:flex;align-items:center}
.minimum .quantity{padding-right:13px}
.minimum.disabled{opacity:.55}
.minimum span{position:absolute;right:calc(50% - 14px);color:var(--control-text);pointer-events:none}
.sales-controls label{display:flex;align-items:center;gap:7px;min-height:20px;font-size:13px;cursor:pointer}
.sales-controls input{
  appearance:none;display:grid;place-items:center;flex:none;width:16px;height:16px;margin:0;
  border:1px solid #858992;border-radius:1px;background:var(--raised);cursor:pointer
}
.sales-controls label:hover input{border-color:var(--lime)}
.sales-controls input:checked{background:var(--lime);border-color:var(--lime);color:var(--stroke)}
.sales-controls input:checked::before{
  content:"";width:6px;height:3px;border:solid currentColor;border-width:0 0 2px 2px;transform:translateY(-1px) rotate(-45deg)
}
@media(max-height:459px),(max-width:257px){
  .restock-surface{--drawer-padding:5px}
  .drawer{--field-height:22px;--field-font:11px;--quantity-width:49px;gap:5px}
  .drawer-head{--header-control-height:27px;gap:6px;padding-right:6px}
  .section-tab{padding-inline:3px;font-size:12px}
  .timing{padding-inline:4px}
  .clock-hint,.clock{width:22px;height:22px;font-size:22px}
  .fields,.drawer-page{gap:5px}
  .sale-group{gap:4px}
  .sale-group>header{margin-bottom:4px}
  .section-title{font-size:15px}
  .drawer-side{width:22px;height:22px}
  .sales-controls label{min-height:17px;font-size:12px}
  .sales-controls input{width:14px;height:14px}
}
@media(max-width:229px){
  .drawer-head{flex-wrap:wrap}
  .section-tabs{flex-basis:100%}
  .timing{margin-inline-start:6px}
}
@media (forced-colors:active){
  .sales-controls input{appearance:auto}
  .sales-controls input:checked::before{content:none}
}
.toast-slot{
  position:absolute;z-index:4;left:12px;bottom:12px;width:min(368px,calc(100% - var(--handle-width) - 24px));
  overflow:clip;container-type:inline-size
}
.restock-surface.left:has(.drawer.open) ~ .toast-slot{
  left:calc(var(--drawer-width) + var(--handle-width) + 12px)
}
.restock-surface:has(.drawer.open) ~ .toast-slot{
  width:clamp(0px,calc(100% - var(--drawer-width) - var(--handle-width) - 24px),368px)
}
.toast-slot[data-no-room]{visibility:hidden}
.error-toast{
  --corner-size:12px;
  position:relative;display:grid;grid-template-columns:34px minmax(0,1fr) 24px;align-items:center;gap:9px;
  padding:9px 11px 12px;background:#ff43c5;color:var(--control-text);
  clip-path:var(--cut-corner);pointer-events:auto;touch-action:none;cursor:grab
}
.error-toast[data-variant=success]{background:#51d48e}
.error-toast[data-variant=partial]{background:#ffbf55}
.error-toast[data-variant=success] .toast-icon,.error-toast[data-variant=partial] .toast-icon{display:block}
.error-toast[data-dragging]{cursor:grabbing}
.toast-icon{justify-self:center;width:32px;height:32px}
.toast-close{display:grid;place-items:center;width:24px;height:24px;padding:0;border:0;background:none;color:inherit}
.toast-close:hover{background:color-mix(in srgb,currentColor 14%,transparent)}
.toast-close:focus-visible{outline-color:currentColor;outline-offset:-2px}
.toast-title{display:block;margin:0 0 2px;font-size:11px;font-weight:700;letter-spacing:.06em}
.toast-detail{display:block;font-size:12px;line-height:1.35;overflow-wrap:anywhere}
@container(max-width:240px){
  .error-toast{grid-template-columns:minmax(0,1fr) 24px;gap:4px;padding-inline:6px;touch-action:pan-y}
  .toast-icon{display:none}
  .error-toast [role=alert]{max-height:min(5rem,24vh);overflow:auto;scrollbar-width:none}
}
.toast-fuse{
  position:absolute;inset:auto 12px 4px;height:5px;display:grid;
  grid-template-columns:repeat(var(--segments),minmax(0,1fr));place-items:center;pointer-events:none
}
.toast-fuse>span{
  width:min(6px,100%);height:100%;
  background:
    linear-gradient(45deg,transparent 38%,currentColor 44% 56%,transparent 62%),
    linear-gradient(-45deg,transparent 38%,currentColor 44% 56%,transparent 62%)
}
.toast-fuse>span:nth-child(4n+1){opacity:.53}
.toast-fuse>span:nth-child(4n+2){opacity:.73}
.toast-fuse>span:nth-child(4n){opacity:.67}
@media(max-width:520px){
  .error-toast[data-variant=success],.error-toast[data-variant=partial]{grid-template-columns:26px minmax(0,1fr) 24px;gap:5px;padding-inline:6px;touch-action:pan-y}
  .error-toast[data-variant=success] .toast-icon,.error-toast[data-variant=partial] .toast-icon{width:24px;height:24px}
}
`;

    const items = {
        ball_kind: [["POKÉ BALL", "poke-ball"], ["GREAT BALL", "great-ball"], ["SUPER BALL", "net-ball"],
            ["ULTRA BALL", "ultra-ball"], ["AFK BALL", "afk-ball"]],
        potion_kind: [["POÇÃO", "potion"], ["SUPERPOÇÃO", "super-potion"], ["HIPERPOÇÃO", "hyper-potion"]],
    };
    const element = (tag, className) => {
        const node = document.createElement(tag);
        if (className) node.className = className;
        return node;
    };
    const uri = (bytes, mime) => `data:${mime};base64,${btoa(String.fromCharCode(...bytes))}`;

    function mountTooltips(root, surface, drawer) {
        const tooltip = element("div", "tip");
        tooltip.hidden = true;
        tooltip.setAttribute("aria-hidden", "true");
        root.append(tooltip);
        let hovered = null;
        let focused = null;

        function position() {
            const trigger = hovered || focused;
            const text = trigger?.dataset.tip
                ? root.getElementById(trigger.dataset.tip)?.textContent
                : trigger?.getAttribute("aria-label");
            if (!text || root.host.hidden || trigger.closest("[hidden], [inert]")) {
                tooltip.hidden = true;
                return;
            }
            const gap = 6;
            const frame = root.host.getBoundingClientRect();
            const anchor = trigger.getBoundingClientRect();
            const edge = drawer.inert || !drawer.contains(trigger) ? anchor : drawer.getBoundingClientRect();
            const right = surface.classList.contains("left");
            const room = (right ? frame.right - edge.right : edge.left - frame.left) - 2 * gap;
            const beside = room >= 72;
            tooltip.textContent = text;
            tooltip.style.maxWidth = `${Math.min(222, beside ? room : Math.max(1, frame.width - 2 * gap))}px`;
            tooltip.hidden = false;
            const { width, height } = tooltip.getBoundingClientRect();
            const x = right ? edge.right + gap : edge.left - width - gap;
            const above = anchor.top - height - gap;
            const y = beside ? anchor.top + (anchor.height - height) / 2
                : above >= frame.top + gap ? above : anchor.bottom + gap;
            tooltip.style.left = `${Math.max(gap, Math.min(x - frame.left, frame.width - width - gap))}px`;
            tooltip.style.top = `${Math.max(gap, Math.min(y - frame.top, frame.height - height - gap))}px`;
        }

        for (const trigger of root.querySelectorAll("[data-tip]")) {
            trigger.addEventListener("pointerenter", () => { hovered = trigger; position(); });
            trigger.addEventListener("pointerleave", () => { hovered = null; position(); });
            trigger.addEventListener("focusin", event => {
                if (event.target.matches(":focus-visible")) { focused = trigger; position(); }
            });
            trigger.addEventListener("focusout", () => { focused = null; position(); });
        }
        drawer.addEventListener("scroll", position, {capture:true});
        return position;
    }

    function mountErrorToast(root, reducedMotion) {
        const slot = element("div", "toast-slot");
        const segments = 28;
        slot.hidden = true;
        slot.innerHTML = `
          <div class="toast-lift"><div class="error-toast" data-variant="error">
            <svg class="toast-icon" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
              <path class="toast-icon-mark" d="M6 2h8l4 4v8l-4 4H6l-4-4V6zM10 5.5v6m0 2v2"/>
            </svg>
            <div class="toast-announcement" role="alert" aria-live="assertive"><strong class="toast-title">ERRO NO HUB</strong><span class="toast-detail"></span></div>
            <button class="toast-close" type="button" aria-label="Fechar aviso">
              <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path d="m2 2 8 8m0-8-8 8"/>
              </svg>
            </button>
            <span class="toast-fuse" style="--segments:${segments}" aria-hidden="true">${"<span></span>".repeat(segments)}</span>
          </div></div>`;
        root.append(slot);
        const lift = slot.firstElementChild;
        const card = slot.querySelector(".error-toast");
        const title = slot.querySelector(".toast-title");
        const announcement = slot.querySelector(".toast-announcement");
        const iconMark = slot.querySelector(".toast-icon-mark");
        const detail = slot.querySelector(".toast-detail");
        const fuse = slot.querySelector(".toast-fuse");
        const ease = "cubic-bezier(.23,1,.32,1)";
        let motion;
        let countdown;
        let drag;
        let active = false;
        const queue = [];

        function move(open) {
            const reduced = reducedMotion.matches;
            const hidden = {opacity:0, transform:reduced ? "none" : "translateY(100%)"};
            const visible = {opacity:1, transform:"none"};
            const current = getComputedStyle(lift);
            const frames = open ? [hidden, visible] : [{opacity:current.opacity, transform:current.transform}, hidden];
            motion?.cancel();
            motion = lift.animate(frames, {duration:reduced ? 120 : open ? 400 : 280, easing:ease, fill:"both"});
            return motion;
        }

        function syncCountdown() {
            if (!countdown || slot.inert) return;
            const noRoom = slot.clientWidth < 96;
            slot.toggleAttribute("data-no-room", noRoom);
            if (noRoom || drag || card.matches(":hover, :focus-within")) countdown.pause();
            else if (countdown.playState === "paused") countdown.play();
        }

        function close() {
            if (slot.hidden || slot.inert) return;
            slot.inert = true;
            countdown?.pause();
            move(false).onfinish = () => {
                slot.hidden = true;
                countdown?.cancel();
                active = false;
                if (queue.length) present(queue.shift());
            };
        }

        card.addEventListener("pointerdown", event => {
            if (event.button !== 0 || !event.isPrimary || event.target.closest("button")) return;
            drag = {id:event.pointerId, y:event.clientY, time:event.timeStamp};
            card.setPointerCapture(event.pointerId);
            card.dataset.dragging = "";
            syncCountdown();
        });
        card.addEventListener("pointermove", event => {
            if (drag?.id !== event.pointerId || reducedMotion.matches) return;
            card.style.translate = `0 ${Math.max(0, event.clientY - drag.y)}px`;
        });
        function endDrag(event) {
            if (drag?.id !== event.pointerId) return;
            const distance = Math.max(0, event.clientY - drag.y);
            const velocity = distance / Math.max(1, event.timeStamp - drag.time);
            drag = null;
            delete card.dataset.dragging;
            if (event.type === "pointerup" && (distance >= 40 || (distance >= 8 && velocity >= .11))) {
                close();
            } else {
                if (distance && !reducedMotion.matches) {
                    card.animate([{translate:`0 ${distance}px`},{translate:"0 0"}], {duration:250, easing:ease});
                }
                card.style.translate = "";
                syncCountdown();
            }
        }
        for (const event of ["pointerup","pointercancel"]) card.addEventListener(event, endDrag);
        for (const event of ["pointerenter","pointerleave","focusin","focusout"]) {
            card.addEventListener(event, () => queueMicrotask(syncCountdown));
        }
        card.addEventListener("keydown", event => {
            if (event.key !== "Escape") return;
            event.stopPropagation();
            close();
        });
        slot.querySelector(".toast-close").addEventListener("click", close);

        new ResizeObserver(syncCountdown).observe(slot);
        function present(event) {
            countdown?.cancel();
            if (drag && card.hasPointerCapture(drag.id)) card.releasePointerCapture(drag.id);
            drag = null;
            delete card.dataset.dragging;
            card.style.translate = "";
            active = event;
            slot.hidden = false;
            slot.inert = false;
            const variant = event.variant === "success" || event.variant === "partial" ? event.variant : "error";
            const marks = {
                error:"M6 2h8l4 4v8l-4 4H6l-4-4V6zM10 5.5v6m0 2v2",
                success:"M10 1.8a8.2 8.2 0 1 0 0 16.4 8.2 8.2 0 0 0 0-16.4zM5.8 10.1l2.8 2.8 5.7-6",
                partial:"M10 1.8a8.2 8.2 0 1 0 0 16.4 8.2 8.2 0 0 0 0-16.4zM10 5.5v5m0 3v.1",
            };
            card.dataset.variant = variant;
            iconMark.setAttribute("d", marks[variant]);
            announcement.setAttribute("role", variant === "error" ? "alert" : "status");
            announcement.setAttribute("aria-live", variant === "error" ? "assertive" : "polite");
            title.textContent = event.title || "ERRO NO HUB";
            detail.textContent = typeof event.detail === "string" ? event.detail : "";
            move(true);
            countdown = fuse.animate([{clipPath:"inset(0 0% 0 0)"},{clipPath:"inset(0 100% 0 0)"}],
                {duration:6000, easing:`steps(${segments}, end)`, fill:"forwards"});
            countdown.onfinish = close;
            syncCountdown();
        }

        return event => {
            if (active) queue.push(event);
            else present(event);
            return () => {
                if (active === event) close();
                const index = queue.indexOf(event);
                if (index >= 0) queue.splice(index, 1);
            };
        };
    }

    const CONNECTION_NOTICE_DELAY_MS = 3000;

    globalThis.mountHubDrawer = (request, reportLocalError = () => {}, hasGameCharacter = () => true) => {
        // Live extension reloads can leave the old controls on the page.
        for (const child of [...document.documentElement.children]) {
            if (!(child instanceof HTMLDivElement)) continue;
            const previous = chrome.dom.openOrClosedShadowRoot(child);
            if (previous?.querySelector("section.drawer#hub-restock")
                && previous.querySelector('button.handle[aria-controls="hub-restock"]')) {
                child.remove();
            }
        }
        const host = element("div");
        const root = host.attachShadow({ mode: "closed" });
        const sheet = new CSSStyleSheet();
        sheet.replaceSync(css);
        const generation = globalThis.pokeAfkDrawerGeneration;
        root.adoptedStyleSheets = generation ? [generation.sheet, sheet] : [sheet];
        const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
        let build = null;

        const handle = element("button", "handle cut-control");
        handle.innerHTML = `<svg class="handle-icon" viewBox="0 0 16 16" aria-hidden="true">
          <path d="M12 3 4 8l8 5V3Z" fill="currentColor" stroke="currentColor" stroke-width="1.8"/>
        </svg>`;
        handle.type = "button";
        handle.setAttribute("aria-label", "Abrir automações");
        handle.setAttribute("aria-expanded", "false");
        handle.dataset.tip = "";
        const presetValues = [[10, "10"], [100, "100"], [1000, "1.000"], [5000, "5.000"], [10000, "10K"]];
        const quantityPresets = label => `<div class="quantity-presets" role="group" aria-label="Quantidades rápidas de ${label}">
            ${presetValues.map(([value, caption]) => `<button type="button" value="${value}" aria-pressed="false"${value === 10000 ? ' aria-label="10K, 10.000 unidades"' : ''} disabled>${caption}</button>`).join("")}
        </div>`;
        const sideSwitch = `<button type="button" class="drawer-side cut-control" aria-label="Mover gaveta para a esquerda" data-tip disabled>
          <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
            <path d="M2 7h10M5 4 2 7l3 3m4-6 3 3-3 3"/>
          </svg>
        </button>`;
        const drawer = element("section", "drawer");
        drawer.id = "hub-restock";
        drawer.setAttribute("aria-label", "Automações da conta");
        drawer.inert = true;
        handle.setAttribute("aria-controls", drawer.id);
        drawer.innerHTML = `
          <header class="drawer-head">
            <nav class="section-tabs" role="tablist" aria-label="Automações">
              <button type="button" class="section-tab cut-control" role="tab" id="tab-sell" aria-controls="page-sell" aria-selected="true">VENDAS</button>
              <button type="button" class="section-tab cut-control" role="tab" id="tab-buy" aria-controls="page-buy" aria-selected="false" tabindex="-1">COMPRAS</button>
            </nav>
            <div class="timing">
            <span class="clock-hint" data-tip="clock-tip" aria-hidden="true">
              <img class="clock" alt="" hidden><span class="clock-fallback" aria-hidden="true">◷</span>
            </span>
            <span id="clock-tip" hidden>Intervalo entre vendas automáticas, em horas.</span>
            <input class="quantity" type="number" inputmode="numeric" data-field="sales_hours" data-tip="clock-tip" aria-label="Intervalo de vendas em horas" aria-describedby="clock-tip" min="1" max="168">
            <input class="quantity" type="number" inputmode="numeric" data-field="hours" data-tip="clock-tip" aria-label="Intervalo de compras em horas" aria-describedby="clock-tip" min="1" max="168" hidden>
          </div></header>
          <section class="drawer-page" id="page-buy" role="tabpanel" aria-labelledby="tab-buy" hidden>
          <header>
            <div class="section-heading"><h3 class="section-title">Reabastecer</h3>${sideSwitch}</div>
            <p class="section-note" id="purchase-note">Confirme uma venda nesta conta para liberar as metas e o Auto de compras.</p>
          </header>
          <div class="fields">
            <div class="field"><span class="field-label">Bolas</span><span class="field-label quantity-label">qnt.</span>
              <input class="quantity" type="number" inputmode="numeric" data-field="ball_target" aria-label="Meta de bolas" min="0" max="100000">
              ${quantityPresets("bolas")}
            </div>
            <div class="field"><span class="field-label">Poções</span><span class="field-label quantity-label">qnt.</span>
              <input class="quantity" type="number" inputmode="numeric" data-field="potion_target" aria-label="Meta de poções" min="0" max="100000">
              ${quantityPresets("poções")}
            </div>
            <div class="field"><span class="field-label">Reanimação</span><span class="field-label quantity-label">qnt.</span>
              <span class="fixed-item"><img class="sprite" data-sprite="revive" alt="" hidden>REVIVER</span>
              <input class="quantity" type="number" inputmode="numeric" data-field="revive_target" aria-label="Meta de Reviver" min="0" max="100000">
              ${quantityPresets("Reviver")}
            </div>
          </div>
          </section>
          <section class="drawer-page" id="page-sell" role="tabpanel" aria-labelledby="tab-sell">
            <div class="sale-group" role="group" aria-labelledby="protect-heading">
              <header>
                <div class="section-heading"><h3 class="section-title" id="protect-heading">Proteção</h3>${sideSwitch}</div>
                <p class="section-note" id="protect-note"></p>
              </header>
              <div class="protection">
                <p class="protect-fixed">Sempre protegidos <strong>Shiny e T1&nbsp;<b>100%</b></strong></p>
                ${[1, 2].map(tier => `
                  <div class="protect-option">
                    <button class="action protect cut-control" type="button" data-protect-tier="${tier - 1}" aria-label="Filtro adicional de IV para T${tier}" aria-pressed="false">T${tier}</button>
                    <label class="minimum disabled"><input class="quantity" type="number" inputmode="numeric" min="0" max="100" value="90" data-minimum="${tier - 1}" aria-label="IV mínimo T${tier}" disabled><span aria-hidden="true">%</span></label>
                  </div>`).join("")}
              </div>
            </div>
            <div class="section-divider" aria-hidden="true"></div>
            <div class="sale-group sales-controls" role="group" aria-labelledby="sales-heading">
              <header>
                <h3 class="section-title" id="sales-heading">Vendas</h3>
                <p class="section-note">Escolha o que vender.</p>
              </header>
              <label><input type="checkbox" data-sale="pokemon"> Vender Pokémon</label>
              <label><input type="checkbox" data-sale="loot"> Vender loot</label>
            </div>
          </section>
          <footer class="actions">
            <p id="pause-note" class="pause-note" role="status" hidden></p>
            <div class="action-tip" data-tip="auto-tip"><button type="button" class="action auto cut-control" aria-pressed="false" aria-describedby="auto-tip">AUTO</button><span id="auto-tip" hidden></span></div>
            <div class="action-tip" data-tip="check-tip"><button type="button" class="action check cut-control" aria-describedby="check-tip" disabled>CHECAR</button><span id="check-tip" hidden></span></div>
          </footer>`;
        const pickers = {};
        for (const [index, [key, options]] of Object.entries(items).entries()) {
            const label = key === "ball_kind" ? "Tipo de bola" : "Tipo de poção";
            const picker = element("details", `picker ${index === 0 ? "ball" : "potion"}`);
            picker.dataset.field = key;
            const summary = element("summary");
            summary.setAttribute("aria-label", label);
            const selected = element("span", "selected");
            const arrow = element("span", "arrow");
            arrow.setAttribute("aria-hidden", "true");
            summary.append(arrow, selected);
            const list = element("div", "choices");
            list.setAttribute("role", "listbox");
            list.setAttribute("aria-label", label);
            options.forEach(([name, sprite], value) => {
                const choice = element("button", "choice");
                choice.type = "button";
                choice.dataset.value = value;
                choice.setAttribute("role", "option");
                const icon = element("img", `sprite ${sprite === "afk-ball" ? "afk" : ""}`);
                icon.dataset.sprite = sprite;
                icon.alt = "";
                icon.hidden = true;
                const text = element("span");
                text.textContent = name;
                choice.append(icon, text);
                list.append(choice);
            });
            picker.append(summary, list);
            drawer.querySelectorAll(".field")[index].prepend(picker);
            pickers[key] = { picker, summary, selected, list, label };
        }
        const handleTrack = element("div", "handle-track");
        const rail = element("div", "handle-rail");
        rail.setAttribute("aria-hidden", "true");
        handleTrack.append(rail, handle);
        const surface = element("div", "restock-surface");
        surface.append(handleTrack, drawer);
        const confirmation = element("dialog", "auto-confirm");
        confirmation.setAttribute("aria-labelledby", "auto-confirm-title");
        confirmation.setAttribute("aria-describedby", "auto-confirm-account auto-confirm-detail");
        confirmation.innerHTML = `
          <header><h2 id="auto-confirm-title"></h2>
            <button type="button" class="confirm-close" aria-label="Fechar confirmação">×</button></header>
          <p class="confirm-account" id="auto-confirm-account"></p>
          <div class="confirm-copy">
            <p id="auto-confirm-detail"></p>
            <section id="auto-confirm-selection" hidden>
              <h3>Metas de estoque</h3><dl class="confirm-goals"></dl>
            </section>
            <section id="auto-confirm-protection" hidden>
              <h3>Proteção padrão</h3>
              <ul class="confirm-defaults" role="list">
                <li>Equipe</li><li>Favoritos</li>
                <li>T1 <b class="confirm-number">100%</b></li>
                <li id="auto-confirm-shiny">Shinies</li>
              </ul>
            </section>
            <section id="auto-confirm-iv" hidden>
              <h3>Proteção da conta</h3><dl class="confirm-iv"></dl>
            </section>
            <p class="confirm-warning" id="auto-confirm-warning" hidden>
              Revise os filtros de IV em <strong>Proteção</strong> antes de ativar.
            </p>
          </div>
          <footer><button type="button" class="confirm-cancel" autofocus>Cancelar</button>
            <button type="button" class="confirm-start">Ativar</button></footer>`;
        const confirmationButtons = [...confirmation.querySelectorAll("button")];
        root.append(surface, confirmation);
        const showToast = mountErrorToast(root, reducedMotion);
        const updateTooltip = mountTooltips(root, surface, drawer);
        document.documentElement.append(host);

        const auto = drawer.querySelector(".auto");
        const autoTip = root.getElementById("auto-tip");
        const pauseNote = root.getElementById("pause-note");
        const check = drawer.querySelector(".check");
        const checkTip = root.getElementById("check-tip");
        const tabs = [...drawer.querySelectorAll(".section-tab")];
        const sideSwitches = [...drawer.querySelectorAll(".drawer-side")];
        const purchasePage = drawer.querySelector("#page-buy");
        const purchaseTargets = [...purchasePage.querySelectorAll(".field input[data-field]")];
        const purchaseNote = root.getElementById("purchase-note");
        const sales = drawer.querySelector("#page-sell");
        const clockTip = root.getElementById("clock-tip");
        const salesHours = drawer.querySelector('[data-field="sales_hours"]');
        const purchaseHours = drawer.querySelector('[data-field="hours"]');
        const protectionNote = root.getElementById("protect-note");
        const tierButtons = [...sales.querySelectorAll("[data-protect-tier]")];
        const minimums = [...sales.querySelectorAll("[data-minimum]")];
        const saleOptions = [...sales.querySelectorAll("input[data-sale]")];
        let state = null;
        let error = false;
        let connectionFailedAt = null;
        let lastFailure = "";
        let lastOperationFailure = "";
        let dismissReturn;
        let localStateErrorActive = false;
        let pending = Promise.resolve();
        let timer = 0;
        let version = 0;
        let suspendedUntil = 0;
        let reopenAfterCheck = false;
        let assetsRequested = false;
        let activation = null;
        let autoPending = false;
        let reviewRequestFailed = false;
        let sideMove = null;
        let resultScope;
        let lastResultId = 0;
        const fieldValue = field => field === "sales_hours" ? state.sales_hours : state.prefs[field];
        const purchaseUnlocked = () => state?.sale_completed === true;

        function feedback() {
            // A native reconnect can briefly outlast the first state poll after an update.
            const failure = connectionFailedAt !== null
                ? (hasGameCharacter() && performance.now() - connectionFailedAt >= CONNECTION_NOTICE_DELAY_MS
                    ? "connection" : "")
                : reviewRequestFailed ? "review_request" : state?.failed ? state.failure_notice || "operation" : error ? "request" : "";
            // Return probes suspend the drawer too. Only a fresh operation resets its notice.
            if (state?.connected && !state.failed) lastOperationFailure = "";
            if (dismissReturn && (!state?.return_pending || !state.failed || state.failure_notice || state.review || state.paused)) {
                dismissReturn();
                dismissReturn = null;
            }
            if (host.hidden) return;
            if (state?.failed && connectionFailedAt === null && !reviewRequestFailed) {
                lastFailure = "";
                const notice = state.failure_notice === null && !state.paused && !state.review && state.return_notice;
                const title = notice?.routine === "purchase"
                    ? notice.variant === "success" ? "Compra concluída" : notice.variant === "partial" ? "Compra parcial" : null
                    : notice?.routine === "sale" && notice.variant === "success" ? "Venda concluída" : null;
                const detail = notice?.activity === "hunt" ? "Retorno à Hunt pendente."
                    : notice?.activity === "fish" ? "Retorno à pesca pendente." : null;
                const key = JSON.stringify([state.account, state.session, state.character, state.operation_id, failure,
                    title && detail ? [notice.routine, notice.variant, notice.activity] : null]);
                if (key === lastOperationFailure) return;
                lastOperationFailure = key;
                dismissReturn?.();
                dismissReturn = null;
                if (title && detail) {
                    if (state.return_pending) dismissReturn = showToast({variant:"error", title, detail});
                    return;
                }
            } else {
                if (failure === lastFailure) return;
                lastFailure = failure;
                if (!failure) return;
            }
            const messages = {
                connection: ["Não foi possível conectar ao Hub"],
                consultation: ["Não foi possível concluir a consulta"],
                purchase: ["Compra não concluída"],
                purchase_review: ["Compra sem confirmação", "Use Checar em Compras antes de reativar o Auto."],
                sale: ["Venda não concluída"],
                sale_review: ["Venda sem confirmação", "Use Checar em Vendas antes de reativar o Auto."],
                request: ["Não foi possível aplicar a alteração"],
                review_request: ["Não foi possível iniciar a conferência", "Confira o resultado no jogo e tente novamente."],
            };
            const [title, detail] = Object.hasOwn(messages, failure) ? messages[failure] : ["Operação não concluída"];
            showToast({variant:"error", title, detail});
        }

        function reportLocalStateError() {
            if (localStateErrorActive) return;
            localStateErrorActive = true;
            reportLocalError();
        }

        function syncActions() {
            const preview = !sales.hidden;
            const connected = state?.connected && hasGameCharacter() && connectionFailedAt === null;
            const canPurchase = purchaseUnlocked();
            purchaseNote.textContent = canPurchase
                ? "Defina as metas de estoque."
                : "Confirme uma venda nesta conta para liberar as metas e o Auto de compras.";
            purchaseTargets.forEach(input => { input.disabled = !canPurchase; });
            purchaseHours.disabled = !canPurchase;
            for (const { picker } of Object.values(pickers)) {
                if (!canPurchase) picker.open = false;
                picker.inert = !canPurchase;
            }
            const protectionReady = connected && Boolean(state.sales);
            const note = state?.connected === false
                ? "Entre no jogo para ajustar a proteção."
                : "Ative T1 ou T2 para proteger a partir do IV mínimo.";
            if (protectionNote.textContent !== note) protectionNote.textContent = note;
            for (const control of [...sideSwitches, ...tierButtons, ...saleOptions]) {
                control.disabled = !protectionReady;
            }
            minimums.forEach((input, tier) => {
                input.disabled = !protectionReady || state.sales.minimum_iv[tier] === null;
                input.parentElement.classList.toggle("disabled", input.disabled);
            });
            salesHours.hidden = !preview;
            purchaseHours.hidden = preview;
            const clockText = `Intervalo entre ${preview ? "vendas" : "compras"} automáticas, em horas.`;
            if (clockTip.textContent !== clockText) clockTip.textContent = clockText;
            check.disabled = !connected || state.busy || (preview && !state.sales);
            const text = preview
                ? "Favorita os protegidos e confere o lote sem vender."
                : "Consultar o estoque agora, sem comprar.";
            if (checkTip.textContent !== text) checkTip.textContent = text;
            const enabled = preview ? state?.sales_enabled : state?.enabled;
            auto.disabled = !connected || autoPending
                || (!enabled && state.busy)
                || (!preview && !enabled && !state?.paused && !canPurchase);
            auto.setAttribute("aria-pressed", String(enabled === true));
            auto.toggleAttribute("data-paused", state?.paused === true);
            pauseNote.hidden = !connected || !state?.paused;
            const review = state?.review === undefined ? state?.failure_notice : state.review;
            const reviewTab = review === "purchase" || review === "purchase_review" ? "Compras"
                : review === "sale" || review === "sale_review" ? "Vendas" : null;
            const pauseText = state?.enabled || state?.sales_enabled
                ? "Auto pausado. Desligue os Autos antes de conferir."
                : reviewTab ? `Auto pausado. Confira o resultado de ${reviewTab} no jogo e clique em Auto para verificar.`
                : "Auto pausado. Confira o resultado no jogo; a rotina que precisa de revisão não foi identificada.";
            if (pauseNote.textContent !== pauseText) pauseNote.textContent = pauseText;
            if (state) {
                const hours = preview ? state.sales_hours : state.prefs.hours;
                const timing = hours === 1 ? "a cada hora" : `a cada ${hours} horas`;
                let tip = enabled ? "Desligue este Auto antes de conferir a pausa."
                    : "Confira o resultado no jogo e clique em Auto para verificar.";
                if (!state.paused) {
                    tip = enabled
                        ? `Ligado. O Hub ${preview ? "vende" : "compra"} ${timing}, ${preview ? "conforme marcado" : "até a meta de estoque"}.`
                        : `Ligue para ${preview ? "vender" : "comprar"} ${timing}, ${preview ? "conforme marcado" : "até a meta de estoque"}.`;
                }
                if (autoTip.textContent !== tip) autoTip.textContent = tip;
            }
            updateTooltip();
        }

        function syncQuantityPresets(input) {
            const group = input.parentElement.querySelector(".quantity-presets");
            if (!group) return;
            for (const button of group.children) {
                button.disabled = !state || (purchasePage.contains(input) && !purchaseUnlocked());
                button.setAttribute("aria-pressed", String(button.value === input.value));
            }
        }

        function display(next) {
            if (confirmation.open && (!next.connected || !activation || next.session !== activation.expected.session
                || (activation.routine === "purchase" && !activation.reviewing
                    && (next.account !== activation.expected.account || next.character !== activation.expected.character
                        || next.sale_completed !== true)))) confirmation.close();
            state = next;
            const left = state.drawer_left === true;
            surface.classList.toggle("left", left);
            const switchLabel = `Mover gaveta para a ${left ? "direita" : "esquerda"}`;
            for (const button of sideSwitches) {
                button.setAttribute("aria-label", switchLabel);
            }
            syncActions();
            if (state.sales) {
                saleOptions.forEach(input => {
                    input.checked = state.sales[input.dataset.sale];
                });
                tierButtons.forEach((button, tier) => {
                    const input = minimums[tier];
                    const iv = state.sales.minimum_iv[tier];
                    button.setAttribute("aria-pressed", String(iv !== null));
                    if (iv !== null && root.activeElement !== input) input.value = iv;
                });
            }
            for (const input of drawer.querySelectorAll("input[data-field]")) {
                const purchaseLocked = (input === purchaseHours || purchasePage.contains(input)) && !purchaseUnlocked();
                if (root.activeElement !== input || purchaseLocked) input.value = fieldValue(input.dataset.field);
                syncQuantityPresets(input);
            }
            for (const [field, { summary, selected, list, label }] of Object.entries(pickers)) {
                const index = state.prefs[field];
                const choice = list.children[index];
                if (!choice) continue;
                for (const option of list.children) option.setAttribute("aria-selected", String(option === choice));
                if (selected.dataset.value !== String(index)) {
                    selected.dataset.value = index;
                    selected.replaceChildren(...Array.from(choice.children, node => node.cloneNode(true)));
                }
                summary.setAttribute("aria-label", `${label}: ${items[field][index][0]}`);
            }
            feedback();
            if (!host.hidden && state.connected) {
                const scope = `${state.account}:${state.session ?? ""}`;
                const currentSession = resultScope === scope;
                if (!currentSession) {
                    resultScope = scope;
                    lastResultId = 0;
                }
                for (const result of state.results ?? []) {
                    if (!Number.isSafeInteger(result?.id) || result.id <= lastResultId) continue;
                    if (result.variant !== "success" && result.variant !== "partial") continue;
                    lastResultId = result.id;
                    if (currentSession) showToast(result);
                }
            }
        }

        function loadAssets() {
            assetsRequested = true;
            void request({action:"asset",name:"images"}).then(images => {
                for (const img of root.querySelectorAll("[data-sprite]")) {
                    const bytes = images[img.dataset.sprite];
                    if (bytes) {
                        img.src = uri(bytes, "image/png");
                        img.hidden = false;
                    }
                }
                if (images.stopwatch) {
                    const image = drawer.querySelector(".clock");
                    const svg = new TextDecoder().decode(Uint8Array.from(images.stopwatch));
                    image.src = "data:image/svg+xml," + encodeURIComponent(svg.replaceAll("currentColor", "#18191c"));
                    image.hidden = false;
                    drawer.querySelector(".clock-fallback").hidden = true;
                }
            }).catch(() => {});
            for (const [name, family] of [["sans", "Hub Tektur"], ["mono", "Hub Mono"]]) {
                void request({action:"asset",name}).then(async bytes => {
                    const font = new FontFace(family, Uint8Array.from(bytes).buffer,
                        {weight: name === "sans" ? "400 900" : "600"});
                    document.fonts.add(await font.load());
                }).catch(() => {});
            }
        }

        function schedule(ms) {
            clearTimeout(timer);
            timer = setTimeout(refresh, ms);
        }
        async function refresh() {
            const currentVersion = version;
            let requestSucceeded = false;
            let next;
            try {
                next = await request({action:"state"});
                requestSucceeded = true;
                if (currentVersion !== version) return;
                if (!next?.prefs || !Number.isInteger(next.account)) {
                    if (next !== false) reportLocalStateError();
                    throw new Error("O Hub retornou um estado inválido.");
                }
                if (suspendedUntil && !next.busy && Date.now() >= suspendedUntil) suspendedUntil = 0;
                connectionFailedAt = null;
                host.hidden = Boolean(suspendedUntil);
                display(next);
                localStateErrorActive = false;
                if (!assetsRequested) loadAssets();
            } catch {
                if (currentVersion !== version) return;
                if (requestSucceeded && next !== false) reportLocalStateError();
                connectionFailedAt = hasGameCharacter() ? connectionFailedAt ?? performance.now() : null;
                if (confirmation.open) confirmation.close();
                syncActions();
                if (suspendedUntil && Date.now() >= suspendedUntil) {
                    suspendedUntil = 0;
                    host.hidden = false;
                }
                feedback();
            }
            if (!suspendedUntil && reopenAfterCheck) {
                reopenAfterCheck = false;
                setOpen(true, false);
            }
            if (currentVersion === version && (!state || !drawer.inert || suspendedUntil
                || connectionFailedAt !== null || state.enabled || state.sales_enabled
                || (state.connected && !hasGameCharacter()))) {
                schedule(suspendedUntil ? 240 : 1000);
            }
        }
        function suspend() {
            if (confirmation.open) confirmation.close();
            if (sideMove) sideMove.reopen = false;
            version++;
            suspendedUntil = Date.now()+700;
            host.hidden = true;
            schedule(300);
        }
        function submit(payload, expected = state) {
            pending = pending.then(async () => {
                version++;
                error = false;
                reviewRequestFailed = false;
                let requestSucceeded = false;
                let next;
                try {
                    next = await request(typeof payload === "function" ? payload(state) : payload, expected);
                    requestSucceeded = true;
                    display(next);
                    localStateErrorActive = false;
                } catch {
                    if (requestSucceeded && next !== false) reportLocalError();
                    error = true;
                    reviewRequestFailed = typeof payload !== "function" && payload.action === "review";
                    lastFailure = "";
                    feedback();
                }
                schedule(160);
            });
            return pending;
        }

        function describeConfirmation(routine, {account, character, prefs, sales}) {
            const purchase = routine === "purchase";
            const sellPokemon = !purchase && sales?.pokemon;
            const sellLoot = !purchase && sales?.loot;
            const targets = purchase ? [
                [items.ball_kind[prefs.ball_kind][0], prefs.ball_target],
                [items.potion_kind[prefs.potion_kind][0], prefs.potion_target],
                ["REVIVER", prefs.revive_target],
            ].filter(([, target]) => target > 0) : [];
            const selection = root.getElementById("auto-confirm-selection");
            selection.querySelector("dl").replaceChildren(...targets.map(([name, target]) => {
                const goal = element("div");
                const label = element("dt");
                label.textContent = name;
                const value = element("dd", "confirm-number");
                value.textContent = target.toLocaleString("pt-BR");
                goal.append(label, value);
                return goal;
            }));
            selection.hidden = !targets.length;

            const tierSection = root.getElementById("auto-confirm-iv");
            const tiers = tierSection.querySelector("dl");
            tiers.replaceChildren();
            if (sellPokemon) {
                sales.minimum_iv.forEach((minimum, index) => {
                    if (minimum === null) return;
                    const label = element("dt");
                    label.textContent = `T${index + 1}`;
                    const threshold = element("dd");
                    const number = element("b", "confirm-number");
                    number.textContent = `${minimum}%`;
                    threshold.append("IV de ", number, " ou mais");
                    tiers.append(label, threshold);
                });
            }
            tierSection.hidden = !tiers.childElementCount;
            root.getElementById("auto-confirm-protection").hidden = !sellPokemon;
            root.getElementById("auto-confirm-warning").hidden = !sellPokemon;

            root.getElementById("auto-confirm-title").textContent = purchase ? "Compras automáticas" : "Vendas automáticas";
            root.getElementById("auto-confirm-account").textContent = `Conta ${account} · ${character}`;
            const detail = root.getElementById("auto-confirm-detail");
            if (targets.length || sellPokemon || sellLoot) {
                const time = element("strong");
                time.textContent = "na hora, ao\u00a0ativar.";
                const action = purchase ? "compras" : "venda";
                const result = purchase ? "O HUB repõe o que falta, conforme o saldo e a disponibilidade."
                    : `Ela vende ${sellLoot && sellPokemon ? "todo o loot e Pokémon elegíveis do\u00a0PC"
                        : sellLoot ? "todo o loot elegível" : "os Pokémon elegíveis do\u00a0PC"}.`;
                detail.replaceChildren(`A primeira rodada de ${action} acontece `, time, ` ${result}`);
            } else {
                detail.textContent = purchase ? "Defina uma meta de estoque para iniciar a primeira rodada de compra."
                    : "Para iniciar a primeira rodada de venda, marque Vender Pokémon ou Vender loot na gaveta.";
            }
        }

        function setAuto(routine, enabled, expected) {
            autoPending = true;
            syncActions();
            return submit({action:"auto", routine, enabled}, expected).finally(() => {
                autoPending = false;
                syncActions();
            });
        }

        function updateSales(edit) {
            submit(current => {
                const settings = structuredClone(current.sales);
                edit(settings);
                return {action:"sales", settings};
            });
        }

        function selectTab(selected) {
            for (const tab of tabs) {
                const active = tab === selected;
                tab.setAttribute("aria-selected", String(active));
                tab.tabIndex = active ? 0 : -1;
                root.getElementById(tab.getAttribute("aria-controls")).hidden = !active;
            }
            syncActions();
        }

        function dismissPickers(except) {
            for (const { picker } of Object.values(pickers)) {
                if (picker !== except) picker.open = false;
            }
        }

        function setOpen(open, restoreFocus = true) {
            if (drawer.inert === !open) return;
            const animate = Boolean(generation && !reducedMotion.matches);
            drawer.inert = !open;
            drawer.classList.toggle("building", animate);
            if (open || !animate) drawer.classList.toggle("open", open);
            handle.setAttribute("aria-expanded", String(open));
            handle.setAttribute("aria-label", open ? "Recolher automações" : "Abrir automações");
            updateTooltip();
            if (animate) {
                if (build) build.reverse();
                else build = generation.generate(surface, {
                    mode: "skeleton", duration: 800, reverse: !open,
                    onDone() {
                        build = null;
                        if (drawer.inert) drawer.classList.remove("open");
                        else drawer.classList.remove("building");
                        updateTooltip();
                    },
                });
            } else build?.cancel();
            if (open) {
                feedback();
                schedule(0);
            } else {
                dismissPickers();
                if (restoreFocus) handle.focus();
            }
            return build?.finished;
        }

        async function moveSide(button) {
            if (sideMove || drawer.inert) return;
            const expected = state;
            const move = {reopen: true};
            sideMove = move;
            const animate = Boolean(generation && !reducedMotion.matches);
            const keepMoving = () => move.reopen && !host.hidden && connectionFailedAt === null
                && state?.connected && state.session === expected.session && state.character === expected.character;
            try {
                if (animate) await setOpen(false);
                if (!keepMoving()) return;
                await submit({action:"set",field:"drawer_left",value:expected.drawer_left !== true}, expected);
                if (animate && keepMoving()) {
                    await setOpen(true);
                    if (keepMoving() && !drawer.inert) button.focus();
                }
            } finally {
                sideMove = null;
            }
        }

        function dismissDrawer(restoreFocus) {
            if (sideMove) sideMove.reopen = false;
            setOpen(false, restoreFocus);
        }

        const closeFromOutside = () => {
            if (!host.hidden) dismissDrawer(false);
        };
        window.addEventListener("click", event => {
            if (event.isTrusted && !event.composedPath().includes(host)) closeFromOutside();
        }, true);
        window.addEventListener("blur", closeFromOutside);
        window.addEventListener("resize", () => {
            build?.cancel();
            updateTooltip();
        });
        reducedMotion.addEventListener("change", () => build?.cancel());

        root.addEventListener("click", event => {
            event.stopPropagation();
            if (!event.isTrusted) return;
            dismissPickers(event.target.closest("details"));
            const button = event.target.closest("button");
            if (button?.matches(".confirm-close, .confirm-cancel") && !autoPending) confirmation.close();
            else if (button?.matches(".confirm-start") && confirmation.open && !autoPending) {
                const { routine, expected, reviewing } = activation;
                if (routine === "purchase" && !reviewing
                    && (!purchaseUnlocked() || state.account !== expected.account || state.character !== expected.character
                        || state.session !== expected.session)) {
                    confirmation.close();
                    syncActions();
                    return;
                }
                confirmationButtons.forEach(button => { button.disabled = true; });
                if (reviewing) {
                    autoPending = true;
                    syncActions();
                    confirmation.close();
                    handle.disabled = true;
                    void Promise.resolve().then(() => setOpen(false, false)).then(() => {
                        reopenAfterCheck = true;
                        suspend();
                        return submit({action:"review", routine}, expected);
                    }).catch(() => {
                        error = true;
                        reviewRequestFailed = true;
                        lastFailure = "";
                        feedback();
                    }).finally(() => {
                        autoPending = false;
                        handle.disabled = false;
                        syncActions();
                    });
                } else {
                    void setAuto(routine, true, expected).finally(() => confirmation.close());
                }
            } else if (button === handle) {
                if (sideMove || !drawer.inert) dismissDrawer();
                else setOpen(true);
            } else if (tabs.includes(button)) selectTab(button);
            else if (sideSwitches.includes(button) && !button.disabled) {
                void moveSide(button);
            } else if (tierButtons.includes(button) && state?.sales) {
                const tier = Number(button.dataset.protectTier);
                const iv = minimums[tier].valueAsNumber;
                updateSales(settings => { settings.minimum_iv[tier] = settings.minimum_iv[tier] === null ? iv : null; });
            } else if (button === auto && !auto.disabled) {
                const routine = sales.hidden ? "purchase" : "sale";
                if (routine === "purchase" && !state.enabled && !state.paused && !purchaseUnlocked()) return;
                if (sales.hidden ? state.enabled : state.sales_enabled) {
                    void setAuto(routine, false, state);
                } else if (!confirmation.open) {
                    const review = state.review === undefined
                        ? ({purchase_review:"purchase", sale_review:"sale"})[state.failure_notice]
                        : state.review;
                    activation = {routine:state.paused ? review : routine, expected:state, reviewing:state.paused};
                    confirmationButtons.forEach(button => { button.disabled = false; });
                    const start = confirmation.querySelector(".confirm-start");
                    if (state.paused) {
                        const known = review === "purchase" || review === "sale";
                        root.getElementById("auto-confirm-title").textContent = "Conferir operação";
                        root.getElementById("auto-confirm-account").textContent = `Conta ${state.account} · ${state.character}`;
                        const autosOff = !state.enabled && !state.sales_enabled;
                        root.getElementById("auto-confirm-detail").textContent = !known
                            ? "Confira o resultado no jogo. A rotina que precisa de revisão não foi identificada."
                            : !autosOff ? "Desligue o Auto em Compras e em Vendas antes de conferir."
                            : state.return_pending ? "O retorno à atividade ainda não foi confirmado. Confira no jogo antes de verificar."
                            : `Confira no jogo o resultado de ${review === "purchase" ? "Compras" : "Vendas"}. A verificação consulta a loja e não compra nem vende.`;
                        for (const id of ["auto-confirm-selection", "auto-confirm-protection", "auto-confirm-iv", "auto-confirm-warning"]) root.getElementById(id).hidden = true;
                        start.textContent = "Já conferi · Verificar";
                        start.disabled = !known || !autosOff || state.return_pending === true;
                    } else {
                        start.textContent = "Ativar";
                        describeConfirmation(routine, activation.expected);
                    }
                    confirmation.showModal();
                }
            } else if (button === check && !check.disabled) {
                const action = sales.hidden ? "inspect" : "sale_preview";
                handle.disabled = true;
                void Promise.resolve(setOpen(false, false)).then(() => {
                    reopenAfterCheck = true;
                    suspend();
                    handle.disabled = false;
                    submit({action});
                });
            } else if (button?.matches(".quantity-presets button") && state) {
                const input = button.closest(".field").querySelector("input[data-field]");
                if (purchasePage.contains(input) && !purchaseUnlocked()) return;
                submit({action:"set", field:input.dataset.field, value:Number(button.value)});
            } else if (button?.matches(".choice") && purchaseUnlocked()) {
                const parent = button.closest("details");
                parent.open = false;
                parent.querySelector("summary").focus();
                submit({action:"set",field:parent.dataset.field,value:Number(button.dataset.value)});
            }
        });
        root.addEventListener("input", event => {
            if (!event.target.matches(".field input[data-field]")) return;
            if (purchasePage.contains(event.target) && !purchaseUnlocked()) {
                event.target.value = fieldValue(event.target.dataset.field);
            }
            syncQuantityPresets(event.target);
        });
        root.addEventListener("change", event => {
            event.stopPropagation();
            if (!event.isTrusted || !state) return;
            const input = event.target;
            if (input.matches("input[data-sale]")) {
                const { checked, dataset: { sale } } = input;
                updateSales(settings => { settings[sale] = checked; });
                return;
            }
            if (input.matches("input[data-minimum]")) {
                const tier = Number(input.dataset.minimum);
                if (input.value === "" || !input.checkValidity()) {
                    input.value = state.sales.minimum_iv[tier] ?? 90;
                } else {
                    const iv = input.valueAsNumber;
                    updateSales(settings => { settings.minimum_iv[tier] = iv; });
                }
                return;
            }
            if (!input.matches("input[data-field]")) return;
            if ((input === purchaseHours || purchasePage.contains(input)) && !purchaseUnlocked()) {
                input.value = fieldValue(input.dataset.field);
                syncQuantityPresets(input);
                return;
            }
            const value = Math.max(Number(input.min),
                Math.min(Number(input.max), Math.round(input.valueAsNumber)));
            if (!Number.isSafeInteger(value)) {
                input.value = fieldValue(input.dataset.field);
                syncQuantityPresets(input);
                return;
            }
            input.value = value;
            syncQuantityPresets(input);
            submit({action:"set",field:input.dataset.field,value});
        });
        root.addEventListener("keydown", event => {
            event.stopPropagation();
            const picker = event.target.closest("details");
            if (event.key === "Escape") {
                if (confirmation.open) {
                    if (!autoPending) confirmation.close();
                }
                else if (picker?.open) {
                    picker.open = false;
                    picker.querySelector("summary").focus();
                } else dismissDrawer();
                event.preventDefault();
            } else if (tabs.includes(event.target) && ["ArrowLeft","ArrowRight"].includes(event.key)) {
                event.preventDefault();
                const next = tabs.find(tab => tab !== event.target);
                selectTab(next);
                next.focus();
            } else if (picker && ["ArrowDown","ArrowUp"].includes(event.key)) {
                event.preventDefault();
                dismissPickers(picker);
                picker.open = true;
                const options = [...picker.querySelectorAll(".choice")];
                const index = options.indexOf(root.activeElement);
                const next = index < 0 ? options.find(option => option.getAttribute("aria-selected") === "true")
                    : options[(index+(event.key === "ArrowDown" ? 1 : -1)+options.length)%options.length];
                next?.focus();
            } else if (event.key === "Enter" && event.target.matches("input.quantity")) {
                event.target.blur();
                event.preventDefault();
            }
        });
        for (const type of ["pointerdown","pointerup","keyup","input","contextmenu"]) {
            root.addEventListener(type, event => event.stopPropagation());
        }
        syncActions();
        void refresh();
        return { suspend, isOpen: () => !host.hidden && (!drawer.inert || confirmation.open) };
    };
})();
