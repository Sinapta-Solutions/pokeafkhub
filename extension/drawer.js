"use strict";

(() => {
    const css = `
*{box-sizing:border-box}
:host{
  all:initial!important;position:fixed!important;inset:0!important;z-index:2147483647!important;pointer-events:none!important;overflow:clip!important;
  --lime:#c9ff47;--lime-hover:#d9f58b;--ink:#eff0f2;--quiet:#b9bec8;--edge:#50545d;
  --menu:#202228;--raised:#2b2e34;--hover:#363a42;--stroke:#090a0c;
  --control-white:#ececee;--control-white-hover:#fff;--control-text:#18191c;
  --cut-corner:polygon(0 0,calc(100% - 5px) 0,100% 5px,100% 100%,0 100%);
  --drawer-width:190px;--drawer-motion:160ms;--picker-motion:120ms;
  font:500 12px "Hub Tektur",system-ui,sans-serif!important;color:var(--ink)!important;color-scheme:dark
}
:host([hidden]),[hidden]{display:none!important}
button,input,summary{font:inherit}
button,summary{cursor:pointer}
button:disabled{opacity:.55;cursor:default}
:focus-visible{outline:1px solid var(--lime);outline-offset:2px}
.cut-control{
  position:relative;isolation:isolate;clip-path:var(--cut-corner);background:var(--stroke);border:0
}
.cut-control::before{
  content:"";position:absolute;z-index:-1;inset:1px;clip-path:var(--cut-corner);background:var(--fill)
}
.cut-control:focus-visible{outline:0}
.cut-control:focus-visible::before{box-shadow:inset 0 0 0 1px currentColor}
.badge{
  display:grid;place-items:center;min-height:var(--field-height);padding:3px 7px;
  font-size:var(--field-font);font-weight:650;white-space:nowrap;clip-path:var(--cut-corner)
}
.restock-surface{position:absolute;inset:0 0 0 auto;width:min(var(--drawer-width),100%)}
.handle-track{
  --handle-size:26px;--stripe-width:3px;--mirror:1;
  /* Keep the outside stroke clear of the browser surface edge. */
  position:absolute;z-index:3;inset:calc(50% - var(--handle-size) / 2) 2px 0 auto;
  width:var(--handle-size);pointer-events:none
}
.handle-track:has(+.drawer.open){
  --mirror:-1;
  right:max(0px,calc(100% - var(--handle-size)))
}
.handle-track::before,.handle-track::after{
  content:"";position:absolute;inset:0 0 auto;height:var(--handle-size);transform:scaleX(var(--mirror))
}
.handle-track::before{
  background:var(--stroke);
  clip-path:polygon(5px 0,100% 0,100% 100%,0 100%,0 5px)
}
.handle-track::after{
  background:var(--fill);
  clip-path:polygon(6px 1px,calc(100% - 1px) 1px,calc(100% - 1px) calc(100% - 1px),
    1px calc(100% - 1px),1px 6px)
}
.handle-stripe{
  position:absolute;inset:calc(var(--handle-size) - 1px) 0 0 auto;width:calc(var(--stripe-width) + 2px);
  background:var(--fill);border:solid var(--stroke);border-width:0 1px 1px
}
.handle-track:has(+.drawer.open) .handle-stripe{left:0;right:auto}
.handle{
  position:absolute;z-index:1;top:0;right:0;width:100%;height:var(--handle-size);padding:0;border:0;
  display:grid;place-items:center;pointer-events:auto
}
.handle,.handle::before{background:transparent}
.handle-track:not(:has(+.drawer.open)) .handle{--cut-corner:polygon(5px 0,100% 0,100% 100%,0 100%,0 5px)}
.handle-track:has(+.drawer.open) .handle-icon{rotate:180deg}
.handle-icon{display:block;width:12px;height:12px}
.drawer{
  --field-height:22px;--field-font:10px;--quantity-width:49px;
  position:absolute;z-index:2;inset:0;width:100%;display:flex;flex-direction:column;
  gap:5px;padding:5px;background:var(--menu);border-left:1px solid var(--edge);box-shadow:-7px 0 13px #0005;
  visibility:hidden;translate:100% 0;pointer-events:none;overflow:hidden auto;
  transition:translate var(--drawer-motion) ease-out,visibility 0s var(--drawer-motion)
}
.drawer.open{visibility:visible;translate:0 0;pointer-events:auto;transition-delay:0s}
.drawer.building{transition:none}
.drawer.building>*{interactivity:inert}
.t-gen{
  z-index:2;--gen-line:#929b7b;--gen-strong:var(--lime);--gen-ink:#c9ff472e;
  --gen-surface:var(--menu);--gen-font:"Hub Mono",monospace
}
@media (prefers-reduced-motion:reduce){:host{--drawer-motion:0ms;--picker-motion:0ms}}
.drawer-head{
  position:relative;display:flex;align-items:center;gap:4px;flex:none;margin:-5px -5px 0;padding:5px;
  background:var(--raised);border-bottom:1px solid var(--edge)
}
.timing{display:flex;flex:none;align-items:center;gap:4px;margin-left:auto}
.clock-hint{display:grid;place-items:center;width:19px;height:var(--field-height);cursor:help}
.clock{display:block;width:16px;height:16px}
.fields{display:grid;gap:5px}
.field{min-width:0;display:grid;grid-template-columns:minmax(0,1fr) var(--quantity-width);align-items:center;gap:2px 4px}
.field-label{grid-column:2;grid-row:1;text-align:center;font-size:10px;font-weight:650;color:var(--quiet);letter-spacing:.02em}
.field .quantity{grid-column:2;grid-row:2}
.field .picker{grid-column:1;grid-row:2}
.fixed-item{
  grid-column:1;grid-row:2;min-height:var(--field-height);padding:0 5px;
  display:flex;align-items:center;gap:4px;font-size:var(--field-font);font-weight:600;
  border:1px solid var(--edge);border-radius:5px 0 0 0;background:var(--raised);color:var(--ink)
}
.picker{position:relative;min-width:0;font-weight:600;font-size:var(--field-font,11px);z-index:0;transition:z-index 0s var(--picker-motion)}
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
.drawer .picker{--field-arrow-width:19px}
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
.drawer .choice{min-height:20px;padding:2px 3px}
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
.timing .quantity{width:var(--quantity-width)}
.actions{position:relative;display:grid;grid-template-columns:1fr 1fr;gap:4px;margin-top:auto}
.action-tip{position:relative;min-width:0}
.action{
  width:100%;min-height:var(--field-height);--fill:var(--raised);color:var(--ink);
  display:flex;align-items:center;justify-content:center;gap:4px;font-size:var(--field-font);font-weight:700;padding:0 6px
}
.badge{background:var(--lime);color:#171b0c}
.handle,.check{color:#171b0c}
.handle-track,.check{--fill:var(--lime)}
.handle-track:has(>.handle:hover),.check:hover{--fill:var(--lime-hover)}
.handle-track:has(>.handle:active),.check:active{--fill:#adc96e}
.auto[aria-pressed=true]{--fill:var(--control-white);color:var(--control-text)}
.auto:hover{--fill:var(--control-white-hover);color:var(--control-text)}
.auto:active{--fill:#cfd0d4;color:var(--control-text)}
.tip{
  display:none;position:absolute;z-index:6;bottom:calc(100% + 5px);left:0;width:max-content;max-width:min(222px,calc(200% + 5px));
  padding:5px 7px;font-size:11px;line-height:1.3;color:var(--ink);background:var(--menu);border:1px solid var(--edge);border-radius:3px;pointer-events:none
}
.action-tip:last-child .tip{left:auto;right:0}
.timing .tip{top:calc(100% + 3px);right:5px;bottom:auto;left:auto;max-width:calc(100% - 10px)}
.action-tip:hover>.tip,.action:focus-visible+.tip,.clock-hint:hover+.tip,.clock-hint:focus-visible+.tip{display:block}

.ball .choices{max-height:min(160px,45vh);overflow:auto}
.potion .choices{max-height:min(101px,33vh);overflow:auto}
.alert{color:var(--quiet);font-size:10px;line-height:1.25;margin:0;overflow-wrap:anywhere}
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

    globalThis.mountHubDrawer = request => {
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

        const badge = element("span", "badge");
        badge.hidden = true;
        const handle = element("button", "handle cut-control");
        handle.innerHTML = `<svg class="handle-icon" viewBox="0 0 12 12" aria-hidden="true">
          <path d="M11 6H1m5-5L1 6l5 5" fill="none" stroke="currentColor" stroke-width="2"/>
        </svg>`;
        handle.type = "button";
        handle.setAttribute("aria-label", "Abrir reposição");
        handle.setAttribute("aria-expanded", "false");
        handle.title = "Reposição";
        const drawer = element("section", "drawer");
        drawer.id = "hub-restock";
        drawer.setAttribute("aria-label", "Reposição da conta");
        drawer.inert = true;
        handle.setAttribute("aria-controls", drawer.id);
        drawer.innerHTML = `
          <header class="drawer-head"><div class="timing">
            <span class="clock-hint" tabindex="0" aria-label="Intervalo da reposição" aria-describedby="clock-tip">
              <img class="clock" alt="" hidden><span class="clock-fallback" aria-hidden="true">◷</span>
            </span>
            <span class="tip" role="tooltip" id="clock-tip">Intervalo entre verificações para reposições em horas.</span>
            <input class="quantity" type="number" inputmode="numeric" data-field="hours" aria-label="Intervalo em horas" min="1" max="168">
          </div></header>
          <div class="fields">
            <div class="field"><span class="field-label">Bolas</span>
              <input class="quantity" type="number" inputmode="numeric" data-field="ball_target" aria-label="Meta de bolas" min="0" max="100000">
            </div>
            <div class="field"><span class="field-label">Poções</span>
              <input class="quantity" type="number" inputmode="numeric" data-field="potion_target" aria-label="Meta de poções" min="0" max="100000">
            </div>
            <div class="field"><span class="field-label">Meta</span>
              <span class="fixed-item"><img class="sprite" data-sprite="revive" alt="" hidden>REVIVER</span>
              <input class="quantity" type="number" inputmode="numeric" data-field="revive_target" aria-label="Meta de Reviver" min="0" max="100000">
            </div>
          </div>
          <div class="actions">
            <div class="action-tip"><button type="button" class="action auto cut-control" aria-pressed="false" aria-describedby="auto-tip">AUTO</button><span id="auto-tip" class="tip" role="tooltip"></span></div>
            <div class="action-tip"><button type="button" class="action check cut-control" aria-describedby="check-tip">CHECAR</button><span id="check-tip" class="tip" role="tooltip">Consultar o estoque agora, sem comprar.</span></div>
          </div>
          <p class="alert" role="status" hidden></p>`;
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
        drawer.querySelector(".drawer-head").prepend(badge);
        const handleTrack = element("div", "handle-track");
        handleTrack.append(element("span", "handle-stripe"), handle);
        const surface = element("div", "restock-surface");
        surface.append(handleTrack, drawer);
        root.append(surface);
        document.documentElement.append(host);

        const auto = drawer.querySelector(".auto");
        const check = drawer.querySelector(".check");
        const alert = drawer.querySelector(".alert");
        let state = null;
        let error = "";
        let connectionError = "Conectando ao Hub…";
        let showCheckResult = false;
        let pending = Promise.resolve();
        let timer = 0;
        let version = 0;
        let suspendedUntil = 0;
        let assetsRequested = false;

        function feedback() {
            const message = error || connectionError
                || (state && (showCheckResult || state.paused || state.busy) ? state.message : "");
            alert.textContent = message;
            alert.hidden = !message;
        }

        function display(next) {
            state = next;
            badge.textContent = `Conta ${state.account}`;
            badge.hidden = false;
            const timing = state.prefs.hours === 1 ? "a cada hora" : `a cada ${state.prefs.hours} horas`;
            auto.setAttribute("aria-pressed", String(state.enabled));
            auto.nextElementSibling.textContent = state.enabled
                ? `Auto ligado. Verifica ${timing} e compra o que falta até a meta.`
                : `Ligue para verificar ${timing} e repor o estoque.`;
            check.disabled = state.busy || !state.connected;
            for (const input of drawer.querySelectorAll("input[data-field]")) {
                if (root.activeElement !== input) input.value = state.prefs[input.dataset.field];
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
                    image.src = "data:image/svg+xml," + encodeURIComponent(svg.replaceAll("currentColor", "#eeebf9"));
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
            try {
                const next = await request({action:"state"});
                if (currentVersion !== version) return;
                if (!next?.prefs || !Number.isInteger(next.account)) throw new Error("O Hub retornou um estado inválido.");
                if (suspendedUntil && !next.busy && Date.now() >= suspendedUntil) suspendedUntil = 0;
                connectionError = "";
                display(next);
                host.hidden = Boolean(suspendedUntil);
                if (!assetsRequested) loadAssets();
            } catch (failure) {
                if (currentVersion !== version) return;
                connectionError = failure.message;
                feedback();
            }
            if (currentVersion === version && (!state || !drawer.inert || suspendedUntil)) {
                schedule(suspendedUntil ? 240 : 1000);
            }
        }
        function suspend() {
            version++;
            suspendedUntil = Date.now()+700;
            host.hidden = true;
            schedule(300);
        }
        function submit(payload) {
            pending = pending.then(async () => {
                version++;
                error = "";
                try {
                    display(await request(payload));
                } catch (failure) {
                    error = failure.message;
                    feedback();
                }
                schedule(160);
            });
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
            handle.setAttribute("aria-label", open ? "Recolher reposição" : "Abrir reposição");
            handle.title = open ? "Recolher reposição" : "Reposição";
            if (animate) {
                if (build) build.reverse();
                else build = generation.generate(surface, {
                    mode: "skeleton", duration: 800, reverse: !open,
                    onDone() {
                        build = null;
                        if (drawer.inert) drawer.classList.remove("open");
                        else drawer.classList.remove("building");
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
        }

        const closeFromOutside = () => {
            if (!host.hidden) setOpen(false, false);
        };
        window.addEventListener("click", event => {
            if (event.isTrusted && !event.composedPath().includes(host)) closeFromOutside();
        }, true);
        window.addEventListener("blur", closeFromOutside);
        window.addEventListener("resize", () => build?.cancel());
        reducedMotion.addEventListener("change", () => build?.cancel());

        root.addEventListener("click", event => {
            event.stopPropagation();
            if (!event.isTrusted) return;
            dismissPickers(event.target.closest("details"));
            const button = event.target.closest("button");
            if (button === handle) setOpen(drawer.inert);
            else if (button === auto && state) submit({action:"set",field:"enabled",value:!state.enabled});
            else if (button === check && state?.connected && !state.busy) {
                showCheckResult = true;
                suspend();
                submit({action:"inspect"});
            } else if (button?.matches(".choice") && state) {
                const parent = button.closest("details");
                parent.open = false;
                parent.querySelector("summary").focus();
                submit({action:"set",field:parent.dataset.field,value:Number(button.dataset.value)});
            }
        });
        root.addEventListener("change", event => {
            event.stopPropagation();
            if (!event.isTrusted || !state || !event.target.matches("input.quantity")) return;
            const input = event.target;
            const value = Math.max(Number(input.min),
                Math.min(Number(input.max), Math.round(input.valueAsNumber)));
            if (!Number.isSafeInteger(value)) {
                input.value = state.prefs[input.dataset.field];
                return;
            }
            input.value = value;
            submit({action:"set",field:input.dataset.field,value});
        });
        root.addEventListener("keydown", event => {
            event.stopPropagation();
            const picker = event.target.closest("details");
            if (event.key === "Escape") {
                if (picker?.open) {
                    picker.open = false;
                    picker.querySelector("summary").focus();
                } else setOpen(false);
                event.preventDefault();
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
        void refresh();
        return { suspend };
    };
})();
