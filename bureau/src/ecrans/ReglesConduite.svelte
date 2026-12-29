<script lang="ts">
  // « Règles de conduite » (B40, D-099). Le moteur dit ce que chaque réglage change et à qui ;
  // l'écran montre et renvoie ce qui est rempli.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { AlerteConduite, EcranReglesConduite, FauteDeclaree, ModeNoteConduite, OngletConduite, PorteeAlerte, SanctionDeclaree, TypeRetire } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Flag from "@lucide/svelte/icons/flag";
  import Gavel from "@lucide/svelte/icons/gavel";
  import BellRing from "@lucide/svelte/icons/bell-ring";
  import Star from "@lucide/svelte/icons/star";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import Hash from "@lucide/svelte/icons/hash";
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

  type Quoi = "" | "faute" | "retirer-faute" | "sanction" | "retirer-sanction" | "alerte" | "retirer-alerte";

  let v = $state<EcranReglesConduite | null>(null);
  let panneau = $state<Quoi>("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let lecture = 0;

  let faute = $state<FauteDeclaree | null>(null);
  let sanction = $state<SanctionDeclaree | null>(null);
  let alerte = $state<AlerteConduite | null>(null);
  let nom = $state("");
  let genre = $state("");
  let gravite = $state("");
  let nature = $state("");
  let visible = $state(true);
  let duree = $state("");
  let cible = $state("0.0");
  let nombre = $state("");
  let portee = $state<PorteeAlerte>("periode");
  // La note de conduite de l'année.
  let mode = $state<ModeNoteConduite>("aucune");
  let coefficient = $state("");
  let exclusion = $state("");
  let surBulletin = $state(false);

  const entier = (t: string) => /^\d+$/.test(t.trim());
  const choisie = $derived(v?.natures.find((n) => n.nature === nature));
  const noteChange = $derived(
    !!v?.note && (mode !== v.note.mode || exclusion !== v.note.exclusion || surBulletin !== v.note.sanctions_bulletin || (mode === "comptee" && coefficient.trim() !== v.note.coefficient)),
  );

  onMount(() => relire());

  function poser(e: EcranReglesConduite) {
    v = e;
    if (!e.note) return;
    mode = e.note.mode;
    coefficient = e.note.coefficient;
    exclusion = e.note.exclusion;
    surBulletin = e.note.sanctions_bulletin;
  }
  // Une réponse tardive ne remplace pas ce qui vient d'être fait (E-124).
  async function relire(vue: object = { annee: v?.annee ?? null, onglet: v?.onglet ?? null }) {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranReglesConduite>("/bureau/regles_conduite", { vue });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function fermer() {
    panneau = "";
    faute = sanction = alerte = null;
    refus = "";
  }
  async function montrer(p: Quoi) {
    panneau = p;
    refus = "";
    await tick();
    document.querySelector(".annee-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function aller(vue: { annee?: string; onglet?: OngletConduite }) {
    fermer();
    relire({ annee: v?.annee ?? null, onglet: v?.onglet ?? null, ...vue });
  }

  function ouvrirFaute(f: FauteDeclaree | null) {
    fermer();
    faute = f;
    nom = f?.libelle ?? "";
    genre = f?.categorie ?? "";
    gravite = f?.gravite ?? "";
    montrer("faute");
  }
  function ouvrirSanction(s: SanctionDeclaree | null) {
    fermer();
    sanction = s;
    nom = s?.libelle ?? "";
    nature = s?.nature ?? "";
    visible = s?.visible ?? true;
    duree = s?.duree ? String(s.duree) : "";
    montrer("sanction");
  }
  function choisirNature(n: string) {
    const avant = choisie;
    nature = n;
    refus = "";
    const x = v?.natures.find((y) => y.nature === n);
    if (!x) return;
    // Le nom que la personne a tapé reste ; un nom proposé suit le choix.
    if (!nom.trim() || nom === avant?.libelle) nom = x.libelle;
    if (!sanction) visible = x.visible;
  }
  function ouvrirAlerte(a: AlerteConduite | null) {
    fermer();
    alerte = a;
    cible = "0.0";
    nombre = a ? String(a.nombre) : "3";
    portee = a?.portee ?? "periode";
    montrer("alerte");
  }

  async function agir(chemin: string, corps: object) {
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranReglesConduite>(`/bureau/regles_conduite/${chemin}`, { annee: v?.annee ?? null, ...corps });
      fermer();
      poser(e);
      window.scrollTo({ top: 0 });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Ce qui a changé entre-temps se montre sous le refus ; la saisie reste.
        if (v?.onglet !== "note") relire();
        else relireVersion();
      }
    } finally {
      envoi = false;
    }
  }
  // La note de conduite n'est pas dans un panneau : après un refus, seule sa version est relue.
  async function relireVersion() {
    const n = ++lecture;
    const e = await lire<EcranReglesConduite>("/bureau/regles_conduite", { vue: { annee: v?.annee ?? null, onglet: "note" } });
    if (n === lecture && e) v = e;
  }
  // La version suit l'écran relu après un refus : corriger puis renvoyer suffit.
  const fauteLue = () => v?.fautes.find((f) => f.faute === faute?.faute)?.version ?? faute?.version;
  const sanctionLue = () => v?.sanctions.find((s) => s.sanction === sanction?.sanction)?.version ?? sanction?.version;
  const alerteLue = () => v?.alertes.find((a) => a.alerte === alerte?.alerte)?.version ?? alerte?.version;

  const enregistrerFaute = () =>
    agir("faute", { faute: faute?.faute ?? null, version: faute ? fauteLue() : null, fiche: { libelle: nom, categorie: genre, gravite } });
  const enregistrerSanction = () =>
    agir("sanction", {
      sanction: sanction?.sanction ?? null,
      version: sanction ? sanctionLue() : null,
      fiche: { libelle: nom, nature, duree_max_jours: choisie?.duree && duree.trim() ? Number(duree) : null, visible },
    });
  function enregistrerAlerte() {
    const quoi = { nombre: Number(nombre), portee };
    if (alerte) agir("changer_alerte", { alerte: alerte.alerte, version: alerteLue(), ...quoi });
    else {
      const [g, c] = cible.split(".").map(Number);
      agir("alerte", { cible: v?.cibles[g].cibles[c].cible, ...quoi });
    }
  }
  const enregistrerNote = () =>
    agir("note", { version: v?.note?.version, fiche: { mode, coefficient, exclusion, sanctions_bulletin: surBulletin } });
</script>

{#snippet boutons(texte: string, bloque = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class="principal" disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : texte}</button>
  </div>
{/snippet}

{#snippet formFaute()}
  <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerFaute(); }}>
    <header class="entete">
      <span class="pastille-icone"><Flag size={24} /></span>
      <div><h1>{faute ? `Modifier « ${faute.libelle} »` : "Ajouter une faute"}</h1><p>{faute?.a_savoir ?? "Elle se choisit ensuite quand on signale un incident."}</p></div>
    </header>
    <div class="corps">
      <div>
        <label class="etiquette" for="faute-nom">Son nom</label>
        <span class="saisie"><PenLine size={18} /><input id="faute-nom" bind:value={nom} placeholder="Par exemple : téléphone en classe" autocomplete="off" /></span>
      </div>
      <div>
        <span class="etiquette" id="faute-genre">De quel genre ?</span>
        <div class="annee-jours" role="group" aria-labelledby="faute-genre">
          {#each v?.categories ?? [] as c (c.valeur)}
            <button type="button" class={["secondaire", genre === c.valeur && "choisie"]} aria-pressed={genre === c.valeur} onclick={() => (genre = c.valeur)}>{c.libelle}</button>
          {/each}
        </div>
      </div>
      <div>
        <span class="etiquette" id="faute-gravite">Quelle gravité ?</span>
        <div class="annee-jours" role="group" aria-labelledby="faute-gravite">
          {#each v?.gravites ?? [] as g (g.valeur)}
            <button type="button" class={["secondaire", gravite === g.valeur && "choisie"]} aria-pressed={gravite === g.valeur} onclick={() => (gravite = g.valeur)}>{g.libelle}</button>
          {/each}
        </div>
      </div>
      {@render boutons(faute ? "Enregistrer" : "Ajouter cette faute", !nom.trim() || !genre || !gravite)}
    </div>
  </form>
{/snippet}

{#snippet formSanction()}
  <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerSanction(); }}>
    <header class="entete">
      <span class="pastille-icone"><Gavel size={24} /></span>
      <div><h1>{sanction ? `Modifier « ${sanction.libelle} »` : "Ajouter une sanction"}</h1><p>{sanction?.a_savoir ?? "Une personne la prononce toujours, élève par élève."}</p></div>
    </header>
    <div class="corps">
      {#if sanction?.nature_figee}
        <p class="info"><Lock size={18} /><span>{sanction.nature_figee}</span></p>
      {:else}
        <div>
          <span class="etiquette" id="sanction-nature">Qu'est-ce que c'est ?</span>
          <div class="annee-jours" role="group" aria-labelledby="sanction-nature">
            {#each v?.natures ?? [] as n (n.nature)}
              <button type="button" class={["secondaire", nature === n.nature && "choisie"]} aria-pressed={nature === n.nature} onclick={() => choisirNature(n.nature)}>{n.libelle}</button>
            {/each}
          </div>
          {#if choisie}<p class="doux regles-aide"><Info size={16} /> {choisie.aide}</p>{/if}
        </div>
      {/if}
      <div class="annee-champs">
        <span>
          <label class="etiquette" for="sanction-nom">Son nom</label>
          <span class="saisie"><PenLine size={18} /><input id="sanction-nom" bind:value={nom} autocomplete="off" /></span>
        </span>
        {#if choisie?.duree}
          <span>
            <label class="etiquette" for="sanction-duree">Au plus <span class="doux">(facultatif)</span></label>
            <span class="saisie"><CalendarClock size={18} /><input id="sanction-duree" inputmode="numeric" bind:value={duree} placeholder="Sans limite" autocomplete="off" /><span class="doux">jours de cours</span></span>
          </span>
        {/if}
      </div>
      <div class="annee-modes" role="group" aria-label="Ce que voit la famille">
        {#each v?.visibilites ?? [] as x (x.valeur)}
          <button type="button" class={["annee-mode", visible === x.valeur && "choisie"]} aria-pressed={visible === x.valeur} onclick={() => (visible = x.valeur)}><strong>{x.libelle}</strong>{x.aide}</button>
        {/each}
      </div>
      {@render boutons(sanction ? "Enregistrer" : "Ajouter cette sanction", !nom.trim() || !nature || (!!duree.trim() && !!choisie?.duree && !entier(duree)))}
    </div>
  </form>
{/snippet}

{#snippet formAlerte()}
  <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerAlerte(); }}>
    <header class="entete">
      <span class="pastille-icone"><BellRing size={24} /></span>
      <div><h1>{alerte ? alerte.fautes : "Ajouter une alerte"}</h1><p>L'élève est signalé à la direction dès que le compte y est.</p></div>
    </header>
    <div class="corps">
      <div class="annee-champs">
        {#if !alerte}
          <span>
            <label class="etiquette" for="alerte-cible">Quelles fautes compter ?</label>
            <span class="saisie"><Flag size={18} />
              <select id="alerte-cible" bind:value={cible}>
                {#each v?.cibles ?? [] as g, i (g.titre)}
                  <optgroup label={g.titre}>{#each g.cibles as c, j (j)}<option value={`${i}.${j}`}>{c.libelle}</option>{/each}</optgroup>
                {/each}
              </select>
            </span>
          </span>
        {/if}
        <span>
          <label class="etiquette" for="alerte-nombre">À partir de combien ?</label>
          <span class="saisie"><Hash size={18} /><input id="alerte-nombre" inputmode="numeric" bind:value={nombre} autocomplete="off" /><span class="doux">fois</span></span>
        </span>
      </div>
      <div class="annee-modes" role="group" aria-label="Sur quelle durée">
        {#each v?.portees ?? [] as p (p.valeur)}
          <button type="button" class={["annee-mode", portee === p.valeur && "choisie"]} aria-pressed={portee === p.valeur} onclick={() => (portee = p.valeur)}><strong>{p.libelle}</strong>{p.aide}</button>
        {/each}
      </div>
      {@render boutons(alerte ? "Enregistrer" : "Ajouter cette alerte", !entier(nombre))}
    </div>
  </form>
{/snippet}

{#snippet retires(titre: string, liste: TypeRetire[], remettre: (r: TypeRetire) => void)}
  {#if liste.length}
    <article class="annee-bloc">
      <h3><Undo2 size={18} /> {titre}</h3>
      <ul class="classes-liste">
        {#each liste as r (r.id)}
          <li><div class="classes-ligne"><div><strong>{r.libelle}</strong></div><button class="lien" disabled={envoi} onclick={() => remettre(r)} aria-label={`Remettre ${r.libelle}`}><Undo2 size={15} /> Remettre</button></div></li>
        {/each}
      </ul>
    </article>
  {/if}
{/snippet}

{#snippet proposer()}
  {#if v?.proposes && !panneau}
    <div class="annee-bloc classes-reprendre">
      <ListChecks size={24} />
      <p>{v.proposes.phrase}</p>
      <button class="principal" disabled={envoi} onclick={() => agir("prendre", { onglet: v?.onglet })}>{envoi ? "…" : v.proposes.bouton}</button>
    </div>
  {/if}
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><ShieldCheck size={17} /><span>{v.resume}</span></p>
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
  {#if v.ferme && (v.onglet === "alertes" || v.onglet === "note")}<p class="info"><Lock size={18} /><span>{v.ferme}</span></p>{/if}

  <ul class="cartes-filtre classes-onglets" aria-label="Que régler ?">
    {#each v.onglets as o (o.onglet)}
      <li>
        <button class={["carte-filtre", o.ton, o.actif && "actif"]} aria-pressed={o.actif} disabled={envoi} onclick={() => aller({ onglet: o.onglet })}>
          <span class="carte-filtre-tete">{#if o.onglet === "fautes"}<Flag size={17} />{:else if o.onglet === "sanctions"}<Gavel size={17} />{:else if o.onglet === "alertes"}<BellRing size={17} />{:else}<Star size={17} />{/if} {o.libelle}</span>
          <span class="carte-filtre-detail">{o.detail}</span>
        </button>
      </li>
    {/each}
  </ul>

  <section class={["annee-corps", charge && "charge"]} inert={charge && !panneau}>
    {#if v.sans_annee && (v.onglet === "alertes" || v.onglet === "note")}
      <ul class="annee-obstacles">
        <li><TriangleAlert size={18} /><span>{v.sans_annee.phrase}</span>
          {#if visibles.includes(v.sans_annee.ecran)}<button type="button" class="secondaire" onclick={() => v?.sans_annee && ouvrir(v.sans_annee.ecran)}>{v.sans_annee.bouton} <ArrowRight size={16} /></button>{/if}</li>
      </ul>
    {/if}
    {#if refus && !panneau && v.onglet !== "note"}<Refus message={refus} />{/if}

    {#if v.onglet === "fautes"}
      {@render proposer()}
      {#if panneau === "faute" && !faute}
        {@render formFaute()}
      {:else}
        <button class="carte-filtre annee-nouvelle classes-nouvelle" disabled={envoi} onclick={() => ouvrirFaute(null)}><Plus size={22} /> Ajouter une faute…</button>
      {/if}
      {#each v.fautes as f (f.faute)}
        {#if panneau === "faute" && faute?.faute === f.faute}
          {@render formFaute()}
        {:else}
          <article class="annee-bloc tarif-court">
            {#if panneau === "retirer-faute" && faute?.faute === f.faute}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("activer_faute", { faute: f.faute, version: fauteLue(), actif: false }); }}>
                <p>{f.retirer}</p>
                {@render boutons("Retirer")}
              </form>
            {:else}
              <div class="classes-ligne regles-ligne">
                <div><strong>{f.libelle}</strong><span class={["pastille", f.ton]}>{f.gravite_dite}</span><span class="doux">{f.genre}{#if f.notee}{" · "}{f.notee}{/if}</span></div>
                <button class="lien" disabled={envoi} onclick={() => ouvrirFaute(f)} aria-label={`Modifier ${f.libelle}`}><Pencil size={15} /> Modifier</button>
                <button class="lien danger" disabled={envoi} onclick={() => { fermer(); faute = f; montrer("retirer-faute"); }} aria-label={`Retirer ${f.libelle}`}><Trash2 size={15} /> Retirer</button>
              </div>
            {/if}
          </article>
        {/if}
      {/each}
      {@render retires("Fautes retirées", v.fautes_retirees, (r) => agir("activer_faute", { faute: r.id, version: r.version, actif: true }))}
    {:else if v.onglet === "sanctions"}
      {@render proposer()}
      {#if panneau === "sanction" && !sanction}
        {@render formSanction()}
      {:else}
        <button class="carte-filtre annee-nouvelle classes-nouvelle" disabled={envoi} onclick={() => ouvrirSanction(null)}><Plus size={22} /> Ajouter une sanction…</button>
      {/if}
      {#each v.sanctions as s (s.sanction)}
        {#if panneau === "sanction" && sanction?.sanction === s.sanction}
          {@render formSanction()}
        {:else}
          <article class="annee-bloc tarif-court">
            {#if panneau === "retirer-sanction" && sanction?.sanction === s.sanction}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("activer_sanction", { sanction: s.sanction, version: sanctionLue(), actif: false }); }}>
                <p>{s.retirer}</p>
                {@render boutons("Retirer")}
              </form>
            {:else}
              <div class="classes-ligne regles-ligne">
                <div><strong>{s.libelle}</strong><span class={["pastille", s.ton]}>{s.niveau}</span><span class="doux regles-vue">{#if s.visible}<Eye size={15} />{:else}<EyeOff size={15} />{/if} {s.visibilite}{#if s.detail}{" · "}{s.detail}{/if}</span></div>
                <button class="lien" disabled={envoi} onclick={() => ouvrirSanction(s)} aria-label={`Modifier ${s.libelle}`}><Pencil size={15} /> Modifier</button>
                <button class="lien danger" disabled={envoi} onclick={() => { fermer(); sanction = s; montrer("retirer-sanction"); }} aria-label={`Retirer ${s.libelle}`}><Trash2 size={15} /> Retirer</button>
              </div>
            {/if}
          </article>
        {/if}
      {/each}
      {@render retires("Sanctions retirées", v.sanctions_retirees, (r) => agir("activer_sanction", { sanction: r.id, version: r.version, actif: true }))}
    {:else if v.onglet === "alertes"}
      {#if v.principe}<p class="info"><ShieldCheck size={18} /><span>{v.principe}</span></p>{/if}
      {#if panneau === "alerte" && !alerte}
        {@render formAlerte()}
      {:else if v.peut_regler}
        <button class="carte-filtre annee-nouvelle classes-nouvelle" disabled={envoi} onclick={() => ouvrirAlerte(null)}><Plus size={22} /> Ajouter une alerte…</button>
      {/if}
      {#if v.sans_alerte && !panneau}<div class="vide"><BellRing size={34} /><p>{v.sans_alerte}</p></div>{/if}
      {#each v.alertes as a (a.alerte)}
        {#if panneau === "alerte" && alerte?.alerte === a.alerte}
          {@render formAlerte()}
        {:else}
          <article class="annee-bloc tarif-court">
            {#if panneau === "retirer-alerte" && alerte?.alerte === a.alerte}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("retirer_alerte", { alerte: a.alerte, version: alerteLue() }); }}>
                <p>Retirer cette alerte ? Les incidents notés ne changent pas.</p>
                {@render boutons("Retirer")}
              </form>
            {:else}
              <div class="classes-ligne regles-ligne">
                <div><strong>{a.fautes}</strong><span class="doux">{a.detail}{#if a.aujourdhui}{" · "}{a.aujourdhui}{/if}</span>{#if a.a_savoir}<span class="annee-alerte"><TriangleAlert size={15} /> {a.a_savoir}</span>{/if}</div>
                {#if v.peut_regler}
                  <button class="lien" disabled={envoi} onclick={() => ouvrirAlerte(a)} aria-label={`Modifier l'alerte : ${a.fautes}, ${a.detail}`}><Pencil size={15} /> Modifier</button>
                  <button class="lien danger" disabled={envoi} onclick={() => { fermer(); alerte = a; montrer("retirer-alerte"); }} aria-label={`Retirer l'alerte : ${a.fautes}, ${a.detail}`}><Trash2 size={15} /> Retirer</button>
                {/if}
              </div>
            {/if}
          </article>
        {/if}
      {/each}
    {:else if v.note}
      <form class="formulaire cloture-confirmer" onsubmit={(ev) => { ev.preventDefault(); enregistrerNote(); }}>
        <header class="entete">
          <span class="pastille-icone"><Star size={24} /></span>
          <div><h1>Note de conduite et bulletin</h1><p>{v.note.a_savoir ?? "Pour toutes les classes de l'année."}</p></div>
        </header>
        <fieldset class="corps regles-note" disabled={!v.peut_regler || envoi}>
          <div>
            <span class="etiquette" id="note-mode">Note de conduite</span>
            <div class="annee-modes" role="group" aria-labelledby="note-mode">
              {#each v.note.modes as m (m.valeur)}
                <button type="button" class={["annee-mode", mode === m.valeur && "choisie"]} aria-pressed={mode === m.valeur} onclick={() => (mode = m.valeur)}><strong>{m.libelle}</strong>{m.aide}</button>
              {/each}
            </div>
            {#if mode === "aucune" && v.note.mode !== "aucune" && v.note.si_aucune}<p class="annee-alerte regles-aide"><TriangleAlert size={16} /> {v.note.si_aucune}</p>{/if}
          </div>
          {#if mode === "comptee"}
            <div class="regles-coefficient">
              <label class="etiquette" for="note-coefficient">Coefficient</label>
              <span class="saisie"><Hash size={18} /><input id="note-coefficient" inputmode="decimal" bind:value={coefficient} autocomplete="off" /></span>
            </div>
          {/if}
          <div>
            <span class="etiquette" id="note-exclusion">Une évaluation manquée pendant une exclusion</span>
            <div class="annee-modes" role="group" aria-labelledby="note-exclusion">
              {#each v.note.exclusions as x (x.valeur)}
                <button type="button" class={["annee-mode", exclusion === x.valeur && "choisie"]} aria-pressed={exclusion === x.valeur} onclick={() => (exclusion = x.valeur)}><strong>{x.libelle}</strong>{x.aide}</button>
              {/each}
            </div>
          </div>
          <div>
            <span class="etiquette" id="note-bulletin">Écrire les sanctions sur le bulletin ?</span>
            <div class="annee-modes" role="group" aria-labelledby="note-bulletin">
              {#each v.note.bulletin as x (x.valeur)}
                <button type="button" class={["annee-mode", surBulletin === x.valeur && "choisie"]} aria-pressed={surBulletin === x.valeur} onclick={() => (surBulletin = x.valeur)}><strong>{x.libelle}</strong>{x.aide}</button>
              {/each}
            </div>
          </div>
          {#if refus}<Refus message={refus} />{/if}
          {#if noteChange}
            <div class="panneau-actions">
              <button type="button" class="secondaire" onclick={() => { refus = ""; if (v) poser(v); }}><X size={16} /> Annuler</button>
              <button class="principal" disabled={mode === "comptee" && !coefficient.trim()}><Check size={18} /> {envoi ? "…" : "Enregistrer"}</button>
            </div>
          {/if}
        </fieldset>
      </form>
    {/if}
  </section>
{/if}
