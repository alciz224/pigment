<script lang="ts">
  // « Messages automatiques » (B41, D-100). Un interrupteur par message, un texte par message ; le
  // moteur dit à qui, quand et par où il part, remplit l'aperçu et compte les SMS.
  import { onDestroy, onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { AnnonceAuto, ApercuAnnonce, CanalExterne, CanalRegle, EcranMessagesAuto, OngletMessages, Renvoi, TextePret } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import BellRing from "@lucide/svelte/icons/bell-ring";
  import MessageSquareText from "@lucide/svelte/icons/message-square-text";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import Moon from "@lucide/svelte/icons/moon";
  import Inbox from "@lucide/svelte/icons/inbox";
  import Eye from "@lucide/svelte/icons/eye";
  import Clock from "@lucide/svelte/icons/clock";
  import Type from "@lucide/svelte/icons/type";
  import Tag from "@lucide/svelte/icons/tag";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Plus from "@lucide/svelte/icons/plus";
  import Lock from "@lucide/svelte/icons/lock";
  import Info from "@lucide/svelte/icons/info";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string, inscription?: string, choisi?: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  type Quoi = "" | "annonce" | "canal" | "eteindre" | "heures" | "texte" | "retirer";
  const RACINE = "/bureau/messages_automatiques";

  let v = $state<EcranMessagesAuto | null>(null);
  let panneau = $state<Quoi>("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let lecture = 0;

  let evenement = $state("");
  let canal = $state<CanalExterne | "">("");
  let pret = $state<TextePret | null>(null);
  // Le message en cours de réglage.
  let destinataires = $state("");
  let resume = $state(false);
  let heure = $state("");
  let canaux = $state<CanalExterne[]>([]);
  let nom = $state("");
  let objet = $state("");
  let texte = $state("");
  let court = $state(false);
  let texteSms = $state("");
  let debut = $state("");
  let fin = $state("");

  let apercu = $state<ApercuAnnonce | null>(null);
  let refusApercu = $state("");
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  let lectureApercu = 0;

  const annonces = $derived(v?.groupes.flatMap((g) => g.annonces) ?? []);
  const annonce = $derived(annonces.find((a) => a.evenement === evenement));

  onMount(() => relire());
  onDestroy(() => clearTimeout(minuterie));

  // Une réponse tardive ne remplace pas ce qui vient d'être fait (E-124).
  async function relire(vue: object = { annee: v?.annee ?? null, onglet: v?.onglet ?? null }) {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranMessagesAuto>(RACINE, { vue });
    if (n !== lecture) return;
    charge = false;
    if (e) v = e;
  }
  function fermer() {
    clearTimeout(minuterie);
    lectureApercu++;
    panneau = "";
    evenement = "";
    canal = "";
    pret = null;
    apercu = null;
    refus = refusApercu = "";
  }
  async function montrer(p: Quoi) {
    panneau = p;
    await tick();
    document.querySelector(".annee-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function aller(vue: { annee?: string; onglet?: OngletMessages }) {
    fermer();
    relire({ annee: v?.annee ?? null, onglet: v?.onglet ?? null, ...vue });
  }

  function ouvrirAnnonce(a: AnnonceAuto) {
    fermer();
    evenement = a.evenement;
    destinataires = a.destinataires;
    resume = a.resume_a !== null;
    heure = a.resume_a ?? v?.heure_proposee ?? "";
    canaux = [...a.canaux];
    objet = a.objet;
    texte = a.texte;
    court = a.texte_sms !== null;
    texteSms = a.texte_sms ?? "";
    montrer("annonce");
    voir();
  }
  const saisie = () => ({
    destinataires,
    resume_a: resume ? heure : null,
    canaux,
    objet,
    texte,
    texte_sms: court && texteSms.trim() ? texteSms : null,
  });
  // L'aperçu suit la frappe, sans rien enregistrer.
  function voir(attente = 0) {
    clearTimeout(minuterie);
    minuterie = setTimeout(async () => {
      const n = ++lectureApercu;
      try {
        const a = await moteur.appeler<ApercuAnnonce>(`${RACINE}/apercu`, { evenement, saisie: { ...saisie(), resume_a: null } });
        if (n !== lectureApercu) return;
        apercu = a;
        refusApercu = "";
      } catch (err) {
        if (n !== lectureApercu) return;
        if (finie(err)) sessionFinie();
        else {
          apercu = null;
          refusApercu = phrase(err);
        }
      }
    }, attente);
  }
  function basculerCanal(c: CanalExterne) {
    canaux = canaux.includes(c) ? canaux.filter((x) => x !== c) : [...canaux, c];
    voir();
  }
  function reprendre() {
    if (!annonce?.propose) return;
    objet = annonce.propose.objet;
    texte = annonce.propose.texte;
    voir();
  }
  function inserer(code: string) {
    const zone = document.querySelector<HTMLTextAreaElement>("#auto-texte");
    const d = zone?.selectionStart ?? texte.length;
    texte = texte.slice(0, d) + code + texte.slice(zone?.selectionEnd ?? d);
    if (panneau === "annonce") voir();
    requestAnimationFrame(() => {
      zone?.focus();
      zone?.setSelectionRange(d + code.length, d + code.length);
    });
  }

  function ouvrirCanal(c: CanalRegle) {
    fermer();
    canal = c.canal;
    nom = c.nom;
    montrer("canal");
  }
  function basculerMoyen(c: CanalRegle) {
    if (c.actif && c.eteindre) {
      fermer();
      canal = c.canal;
      montrer("eteindre");
    } else if (!c.actif && c.demande_nom) ouvrirCanal(c);
    else {
      fermer();
      reglerCanal(c, !c.actif);
    }
  }
  const reglerCanal = (c: CanalRegle, actif: boolean) =>
    agir("canal", { canal: c.canal, version: c.version, nom: actif && c.demande_nom && panneau === "canal" ? nom : null, actif });
  function ouvrirHeures() {
    fermer();
    debut = v?.heures?.debut ?? "";
    fin = v?.heures?.fin ?? "";
    montrer("heures");
  }
  function ouvrirTexte(t: TextePret | null) {
    fermer();
    pret = t;
    nom = t?.nom ?? "";
    objet = t?.objet ?? "";
    texte = t?.contenu ?? "";
    montrer("texte");
  }
  // La version suit l'écran relu après un refus : corriger puis renvoyer suffit.
  const texteLu = () => v?.textes.find((t) => t.texte === pret?.texte)?.version ?? pret?.version;

  async function agir(chemin: string, corps: object) {
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranMessagesAuto>(`${RACINE}/${chemin}`, { annee: v?.annee ?? null, ...corps });
      fermer();
      v = e;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        relire();
      }
    } finally {
      envoi = false;
    }
  }
</script>

{#snippet boutons(libelle: string, bloque = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class="principal" disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : libelle}</button>
  </div>
{/snippet}

{#snippet renvoi(r: Renvoi)}
  <span>{r.phrase}</span>
  {#if visibles.includes(r.ecran)}<button type="button" class="secondaire" onclick={() => ouvrir(r.ecran)}>{r.bouton} <ArrowRight size={16} /></button>{/if}
{/snippet}

{#snippet champs(liste: { code: string; libelle: string }[])}
  <div class="ecrire-champs">
    <span class="aide-champ">Insérer :</span>
    {#each liste as c (c.code)}
      <button type="button" class="ecrire-champ" onclick={() => inserer(c.code)}><Plus size={13} /> {c.libelle}</button>
    {/each}
  </div>
{/snippet}

{#snippet formAnnonce(a: AnnonceAuto)}
  <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("regler", { evenement: a.evenement, version: a.version, saisie: saisie() }); }}>
    <header class="entete">
      <span class="pastille-icone"><BellRing size={24} /></span>
      <div><h1>{a.libelle}</h1><p>{a.aide}</p></div>
    </header>
    <div class="corps">
      <div class="auto-reglage">
        <div>
          <div class="champ">
            <label class="etiquette" for="auto-objet">Titre</label>
            <span class="saisie"><Type size={18} /><input id="auto-objet" bind:value={objet} oninput={() => voir(400)} autocomplete="off" /></span>
          </div>
          <div class="champ">
            <label class="etiquette" for="auto-texte">Message</label>
            <textarea id="auto-texte" class="ecrire-texte" rows="4" bind:value={texte} oninput={() => voir(400)}></textarea>
            {@render champs(a.champs)}
            {#if a.propose}<button type="button" class="lien" onclick={reprendre}><Undo2 size={15} /> Reprendre le texte proposé</button>{/if}
          </div>
          {#if a.choisir_destinataires}
            <div>
              <span class="etiquette" id="auto-qui">À qui ?</span>
              <div class="annee-modes" role="group" aria-labelledby="auto-qui">
                {#each v?.destinataires ?? [] as d (d.valeur)}
                  <button type="button" class={["annee-mode", destinataires === d.valeur && "choisie"]} aria-pressed={destinataires === d.valeur} onclick={() => (destinataires = d.valeur)}><strong>{d.libelle}</strong>{d.aide}</button>
                {/each}
              </div>
            </div>
          {/if}
          {#if a.choisir_rythme}
            <div>
              <span class="etiquette" id="auto-quand">Quand ?</span>
              <div class="annee-modes" role="group" aria-labelledby="auto-quand">
                {#each v?.rythmes ?? [] as r (r.valeur)}
                  <button type="button" class={["annee-mode", resume === r.valeur && "choisie"]} aria-pressed={resume === r.valeur} onclick={() => (resume = r.valeur)}><strong>{r.libelle}</strong>{r.aide}</button>
                {/each}
              </div>
            </div>
            {#if resume}
              <div class="champ">
                <label class="etiquette" for="auto-heure">À quelle heure ?</label>
                <span class="saisie auto-heure"><Clock size={18} /><input id="auto-heure" type="time" bind:value={heure} required /></span>
                <span class="aide-champ">Choisir une heure où l'ordinateur de l'école est allumé.</span>
              </div>
            {/if}
          {/if}
          <div class="champ">
            <span class="etiquette">Par où ?</span>
            {#if v?.canaux_offerts.length}
              <div class="ecrire-canaux">
                <span class="ecrire-canal fixe"><Inbox size={16} /> Boîte de réception</span>
                {#each v.canaux_offerts as c (c.canal)}
                  <label class="ecrire-canal"><input type="checkbox" checked={canaux.includes(c.canal)} onchange={() => basculerCanal(c.canal)} /> {c.libelle}</label>
                {/each}
              </div>
              {#if canaux.includes("sms")}
                <label class="ecrire-canal"><input type="checkbox" bind:checked={court} onchange={() => voir()} /> Un texte plus court pour le SMS</label>
                {#if court}<textarea aria-label="Texte du SMS" id="auto-sms" class="ecrire-texte" rows="2" bind:value={texteSms} oninput={() => voir(400)}></textarea>{/if}
              {/if}
            {:else}
              <span class="aide-champ ecrire-sans-canal"><Inbox size={15} /> {v?.sans_canal}</span>
            {/if}
          </div>
        </div>
        <div class="auto-apercu" aria-live="polite">
          <h2><Eye size={17} /> Ce que la famille lira</h2>
          {#if refusApercu}
            <Refus message={refusApercu} />
          {:else if apercu}
            <div><strong>{apercu.objet}</strong><p class="ecrire-bulle">{apercu.contenu}</p></div>
            {#if apercu.sms}
              <div><span class="etiquette"><Smartphone size={15} /> Par SMS</span><p class="ecrire-bulle">{apercu.sms}</p><span class="doux">{apercu.cout}</span></div>
            {/if}
            <span class="doux">Exemple avec un élève inventé.</span>
          {/if}
        </div>
      </div>
      {@render boutons(a.actif ? "Enregistrer" : "Enregistrer et allumer", !objet.trim() || !texte.trim() || !!refusApercu || (resume && !heure))}
    </div>
  </form>
{/snippet}

{#snippet formTexte()}
  <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("texte", { texte: pret?.texte ?? null, version: pret ? texteLu() : null, saisie: { nom, objet, contenu: texte } }); }}>
    <header class="entete">
      <span class="pastille-icone"><MessageSquareText size={24} /></span>
      <div><h1>{pret ? `Modifier « ${pret.nom} »` : "Ajouter un texte prêt"}</h1><p>On le choisit par son nom, puis on le change si besoin avant d'envoyer.</p></div>
    </header>
    <div class="corps">
      <div class="annee-champs">
        <span>
          <label class="etiquette" for="pret-nom">Son nom</label>
          <span class="saisie"><Tag size={18} /><input id="pret-nom" bind:value={nom} placeholder="Par exemple : réunion de parents" autocomplete="off" /></span>
        </span>
        <span>
          <label class="etiquette" for="pret-objet">Titre du message</label>
          <span class="saisie"><Type size={18} /><input id="pret-objet" bind:value={objet} autocomplete="off" /></span>
        </span>
      </div>
      <div class="champ">
        <label class="etiquette" for="auto-texte">Message</label>
        <textarea id="auto-texte" class="ecrire-texte" rows="4" bind:value={texte}></textarea>
        {@render champs(v?.champs_textes ?? [])}
      </div>
      {@render boutons(pret ? "Enregistrer" : "Ajouter ce texte", !nom.trim() || !objet.trim() || !texte.trim())}
    </div>
  </form>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><BellRing size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.annees.length}
      <label class="classes-annee">
        <CalendarRange size={17} />
        <select aria-label="Année" value={v.annee} disabled={envoi} onchange={(ev) => aller({ annee: ev.currentTarget.value })}>
          {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
        </select>
      </label>
    {/if}
  </header>

  {#if v.fait}<p class="bandeau-fait"><CircleCheck size={18} /> {v.fait}</p>{/if}
  {#if v.ferme && v.onglet === "annonces"}<p class="info"><Lock size={18} /><span>{v.ferme}</span></p>{/if}

  <ul class="cartes-filtre classes-onglets" aria-label="Que régler ?">
    {#each v.onglets as o (o.onglet)}
      <li>
        <button class={["carte-filtre", o.ton, o.actif && "actif"]} aria-pressed={o.actif} disabled={envoi} onclick={() => aller({ onglet: o.onglet })}>
          <span class="carte-filtre-tete">{#if o.onglet === "annonces"}<BellRing size={17} />{:else if o.onglet === "dehors"}<Smartphone size={17} />{:else}<MessageSquareText size={17} />{/if} {o.libelle}</span>
          <span class="carte-filtre-detail">{o.detail}</span>
        </button>
      </li>
    {/each}
  </ul>

  <section class={["annee-corps", charge && "charge"]} inert={charge && !panneau}>
    {#if (v.hors_ligne && v.onglet !== "textes") || (v.sans_annee && v.onglet === "annonces")}
      <ul class="annee-obstacles">
        {#if v.sans_annee && v.onglet === "annonces"}<li><CalendarDays size={18} />{@render renvoi(v.sans_annee)}</li>{/if}
        {#if v.hors_ligne}<li><TriangleAlert size={18} />{@render renvoi(v.hors_ligne)}</li>{/if}
      </ul>
    {/if}
    <p class="doux regles-aide"><Info size={16} /> {v.principe}</p>
    {#if refus && !panneau}<Refus message={refus} />{/if}

    {#if v.onglet === "annonces"}
      {#if v.proposes && !panneau}
        <div class="annee-bloc classes-reprendre">
          <Sparkles size={24} />
          <p>{v.proposes.phrase}</p>
          <button class="principal" disabled={envoi} onclick={() => agir("commencer", {})}>{envoi ? "…" : v.proposes.bouton}</button>
        </div>
      {/if}
      {#each v.groupes as g (g.titre)}
        <article class="annee-bloc">
          <h3>{g.titre}</h3>
          <ul class="auto-groupe">
            {#each g.annonces as a (a.evenement)}
              <li>
                {#if panneau === "annonce" && evenement === a.evenement}
                  {@render formAnnonce(a)}
                {:else}
                  <div class="auto-ligne">
                    <button class="interrupteur" role="switch" aria-checked={a.actif} aria-label={a.libelle} disabled={envoi || !v.peut_regler} onclick={() => { fermer(); agir("activer", { evenement: a.evenement, version: a.version, actif: !a.actif }); }}></button>
                    <div class="auto-dit"><strong>{a.libelle}</strong><span class="doux">{a.aide}</span>{#if a.detail}<span class="auto-detail">{a.detail}</span>{/if}</div>
                    {#if v.peut_regler}<button class="lien" disabled={envoi} onclick={() => ouvrirAnnonce(a)} aria-label={`Régler ${a.libelle}`}><Pencil size={15} /> Régler</button>{/if}
                    {#if a.manque}<p class="auto-manque"><TriangleAlert size={16} />{@render renvoi(a.manque)}</p>{/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        </article>
      {/each}
    {:else if v.onglet === "dehors"}
      <article class="annee-bloc">
        <h3><Smartphone size={18} /> Prévenir aussi par</h3>
        {#each v.canaux as c (c.canal)}
          <div class="auto-canal">
            <div class="auto-ligne">
              <button class="interrupteur" role="switch" aria-checked={c.actif} aria-label={c.libelle} disabled={envoi} onclick={() => basculerMoyen(c)}></button>
              <div class="auto-dit"><strong>{c.libelle}{#if c.actif && c.demande_nom}{" · "}{c.nom}{/if}</strong><span class="doux">{c.aide}</span>{#if c.credit}<span class={["auto-credit", c.ton]}>{c.credit}</span>{/if}</div>
              {#if c.actif && c.demande_nom && canal !== c.canal}<button class="lien" disabled={envoi} onclick={() => ouvrirCanal(c)}><Pencil size={15} /> Changer le nom</button>{/if}
            </div>
            {#if panneau === "canal" && canal === c.canal}
              <form class="auto-nom annee-panneau" onsubmit={(ev) => { ev.preventDefault(); reglerCanal(c, true); }}>
                <span>
                  <label class="etiquette" for="canal-nom">Le nom que la famille verra</label>
                  <span class="saisie"><Tag size={18} /><input id="canal-nom" bind:value={nom} maxlength="11" autocomplete="off" /></span>
                  <span class="aide-champ">11 lettres ou chiffres au plus, sans accent.</span>
                </span>
                {@render boutons(c.actif ? "Enregistrer" : "Allumer", !nom.trim())}
              </form>
            {:else if panneau === "eteindre" && canal === c.canal}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); reglerCanal(c, false); }}>
                <p>{c.eteindre}</p>
                {@render boutons("Éteindre")}
              </form>
            {/if}
          </div>
        {/each}
      </article>
      {#if v.heures}
        <article class="annee-bloc">
          <h3><Moon size={18} /> Heures calmes</h3>
          {#if panneau === "heures"}
            <form class="annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("heures", { version: v?.heures?.version ?? null, debut, fin }); }}>
              <div class="annee-champs">
                <span><label class="etiquette" for="calme-debut">De</label><span class="saisie"><Clock size={18} /><input id="calme-debut" type="time" bind:value={debut} required /></span></span>
                <span><label class="etiquette" for="calme-fin">À</label><span class="saisie"><Clock size={18} /><input id="calme-fin" type="time" bind:value={fin} required /></span></span>
              </div>
              {@render boutons("Enregistrer", !debut || !fin)}
            </form>
          {:else}
            <div class="classes-ligne"><div><span>{v.heures.phrase}</span></div><button class="lien" disabled={envoi} onclick={ouvrirHeures} aria-label="Modifier les heures calmes"><Pencil size={15} /> Modifier</button></div>
          {/if}
        </article>
      {/if}
    {:else}
      {#if panneau === "texte" && !pret}
        {@render formTexte()}
      {:else}
        <button class="carte-filtre annee-nouvelle classes-nouvelle" disabled={envoi} onclick={() => ouvrirTexte(null)}><Plus size={22} /> Ajouter un texte prêt…</button>
      {/if}
      {#if v.sans_texte && !panneau}<p class="doux">{v.sans_texte}</p>{/if}
      {#each v.textes as t (t.texte)}
        {#if panneau === "texte" && pret?.texte === t.texte}
          {@render formTexte()}
        {:else}
          <article class="annee-bloc tarif-court">
            {#if panneau === "retirer" && pret?.texte === t.texte}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("activer_texte", { texte: t.texte, version: texteLu(), actif: false }); }}>
                <p>{t.retirer}</p>
                {@render boutons("Retirer")}
              </form>
            {:else}
              <div class="classes-ligne">
                <div class="auto-dit"><strong>{t.nom}</strong><span class="doux auto-texte">{t.contenu}</span></div>
                <button class="lien" disabled={envoi} onclick={() => ouvrirTexte(t)} aria-label={`Modifier ${t.nom}`}><Pencil size={15} /> Modifier</button>
                <button class="lien danger" disabled={envoi} onclick={() => { fermer(); pret = t; montrer("retirer"); }} aria-label={`Retirer ${t.nom}`}><Trash2 size={15} /> Retirer</button>
              </div>
            {/if}
          </article>
        {/if}
      {/each}
      {#if v.textes_retires.length}
        <article class="annee-bloc">
          <h3><Undo2 size={18} /> Textes retirés</h3>
          <ul class="classes-liste">
            {#each v.textes_retires as t (t.texte)}
              <li><div class="classes-ligne"><div><strong>{t.nom}</strong></div><button class="lien" disabled={envoi} onclick={() => agir("activer_texte", { texte: t.texte, version: t.version, actif: true })} aria-label={`Remettre ${t.nom}`}><Undo2 size={15} /> Remettre</button></div></li>
            {/each}
          </ul>
        </article>
      {/if}
    {/if}
  </section>
{:else}
  <p class="doux">Un instant…</p>
{/if}
