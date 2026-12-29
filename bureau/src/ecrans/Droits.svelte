<script lang="ts">
  // « Droits particuliers » (B36, D-095) : une carte par rôle, on l'ouvre, on coche. Le moteur
  // écrit chaque droit en mots de tous les jours et dit ce qui se règle ; l'écran montre et renvoie.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { CarteRole, Cible, DroitVu, EcranDroits } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import UserRound from "@lucide/svelte/icons/user-round";
  import BadgeCheck from "@lucide/svelte/icons/badge-check";
  import Plus from "@lucide/svelte/icons/plus";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Lock from "@lucide/svelte/icons/lock";
  import Info from "@lucide/svelte/icons/info";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranDroits | null>(null);
  let coches = $state<string[]>([]);
  // Les sujets dépliés : gardés ici, sinon cocher un droit refermerait le sien.
  let plis = $state<string[]>([]);
  let panneau = $state<"" | "creer" | "renommer" | "retirer" | "habituel">("");
  let nom = $state("");
  let modele = $state<string | null>(null);
  let envoi = $state(false);
  let refus = $state("");

  const f = $derived(v?.fiche ?? null);
  const change = $derived(!!f && (coches.length !== f.avant.length || f.avant.some((c) => !coches.includes(c))));
  const code = (c: Cible) => ("Role" in c ? c.Role : c.Fonction);

  onMount(() => aller(null));

  function poser(e: EcranDroits) {
    v = e;
    coches = [...(e.fiche?.avant ?? [])];
    plis = e.fiche?.groupes.length === 1 ? [e.fiche.groupes[0].titre] : [];
    fermer();
    window.scrollTo({ top: 0 });
  }
  function fermer() {
    panneau = "";
    refus = "";
  }
  async function aller(cible: Cible | null) {
    const e = await lire<EcranDroits>("/bureau/droits", { vue: { cible } });
    if (e) poser(e);
  }
  async function agir(chemin: string, corps: object) {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranDroits>(`/bureau/droits/${chemin}`, corps));
    } catch (err) {
      if (finie(err)) return sessionFinie();
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
  function plier(titre: string, ouvert: boolean) {
    if (ouvert !== plis.includes(titre)) plis = ouvert ? [...plis, titre] : plis.filter((t) => t !== titre);
  }
  function basculer(d: DroitVu) {
    coches = coches.includes(d.code) ? coches.filter((c) => c !== d.code) : [...coches, d.code];
  }
  const coche = (d: DroitVu) => (d.fixe ? d.accorde : coches.includes(d.code));
</script>

{#snippet cartes(liste: CarteRole[], titre: string)}
  <ul class="droits-cartes" aria-label={titre}>
    {#each liste as c (JSON.stringify(c.cible))}
      <li>
        <button type="button" class="droits-carte" disabled={envoi} onclick={() => aller(c.cible)}>
          <BadgeCheck size={22} />
          <strong>{c.libelle}</strong>
          <span class="doux">{c.detail}</span>
          <span class="droits-carte-pied">
            {#if c.personnes}<span>{c.personnes}</span>{/if}
            <span class={c.ton === "neutre" ? "doux" : ["pastille", c.ton]}>{c.etat}</span>
          </span>
        </button>
      </li>
    {/each}
  </ul>
{/snippet}

{#snippet boutons(texte: string, bloque = false, danger = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class={["principal", danger && "danger"]} disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : texte}</button>
  </div>
{/snippet}

{#snippet champNom()}
  <span>
    <label class="etiquette" for="fonction-nom">Nom de la fonction</label>
    <span class="saisie"><PenLine size={18} /><input id="fonction-nom" bind:value={nom} oninput={() => (refus = "")} maxlength="60" placeholder="Économe, Surveillant général…" autocomplete="off" /></span>
  </span>
{/snippet}

{#if v}
  {#if f}
    <button type="button" class="lien droits-retour" onclick={() => aller(null)}><ArrowLeft size={17} /> Tous les rôles</button>
  {/if}
  <header class="bandeau">
    <div>
      <h1>{f ? f.libelle : v.titre}</h1>
      <p><ShieldCheck size={17} /><span>{f ? f.detail : v.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if !f}<button class="principal bandeau-bouton" disabled={envoi} onclick={() => { fermer(); nom = ""; modele = null; panneau = "creer"; }}><Plus size={18} /> Créer une fonction</button>{/if}
    </div>
  </header>

  {#if v.fait}
    <Fait texte={v.fait} de={v}>
      {#if v.ensuite && visibles.includes(v.ensuite.ecran)}
        <span class="jours-ensuite">{v.ensuite.phrase} <button type="button" class="lien jours-lien" onclick={() => ouvrir(v!.ensuite!.ecran)}>{v.ensuite.bouton} <ArrowRight size={16} /></button></span>
      {/if}
    </Fait>
  {/if}

  {#if f}
    {#if f.bloque}
      <p class="info"><Info size={18} /><span>{f.bloque}</span></p>
    {:else if panneau === "renommer"}
      <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("renommer", { fonction: code(f.cible), avant: f.libelle, nom }); }}>
        {@render champNom()}
        {@render boutons("Enregistrer", !nom.trim() || nom.trim() === f.libelle)}
      </form>
    {:else if panneau === "retirer"}
      <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("retirer", { fonction: code(f.cible) }); }}>
        <p>{f.retirer}</p>
        {@render boutons("Retirer la fonction", false, true)}
      </form>
    {:else if panneau === "habituel"}
      <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("habituel", { role: code(f.cible), avant: f.avant }); }}>
        <p>Les changements de l'école pour ce rôle seront annulés.</p>
        {@render boutons("Revenir au réglage habituel")}
      </form>
    {:else if f.fonction || f.ecart}
      <div class="impaye-actions">
        {#if f.fonction}
          <button class="secondaire" onclick={() => { fermer(); nom = f.libelle; panneau = "renommer"; }}><Pencil size={17} /> Renommer</button>
          <button class="lien danger" onclick={() => { fermer(); panneau = "retirer"; }}><Trash2 size={16} /> Retirer la fonction</button>
        {:else}
          <button class="secondaire" onclick={() => { fermer(); panneau = "habituel"; }}><Undo2 size={17} /> Revenir au réglage habituel</button>
        {/if}
      </div>
    {/if}
    <form class="feuille corps droits-fiche" onsubmit={(ev) => { ev.preventDefault(); agir("regler", { cible: f.cible, avant: f.avant, voulus: coches }); }}>
      {#each f.groupes as g (g.titre)}
        {const n = $derived(g.droits.filter(coche).length)}
        {const ecarts = $derived(g.droits.filter((d) => !d.fixe && d.habituel !== null && d.habituel !== coche(d)).length)}
        <details class="droits-groupe" open={plis.includes(g.titre)} ontoggle={(ev) => plier(g.titre, ev.currentTarget.open)}>
          <summary>
            <ChevronDown size={18} />
            <strong>{g.titre}</strong>
            {#if ecarts}<span class="pastille info">{ecarts} changé{ecarts > 1 ? "s" : ""}</span>{/if}
            <span class="doux">{n} sur {g.droits.length}</span>
          </summary>
          <div class="droits-liste">
            {#each g.droits as d (d.code)}
              {const oui = $derived(coche(d))}
              <button type="button" class={["droits-droit", oui && "choisie"]} aria-pressed={oui} disabled={!!f.bloque || d.fixe} onclick={() => basculer(d)}>
                <span class="personnel-coche">{#if oui}<Check size={15} />{/if}</span>
                <span>{d.libelle}</span>
                {#if d.fixe}<Lock size={16} aria-label="Ne se change pas" />
                {:else if d.habituel !== null && d.habituel !== oui}<span class="pastille info">{oui ? "Ajouté" : "Retiré"}</span>{/if}
              </button>
            {/each}
          </div>
        </details>
      {/each}
      {#if change && !panneau}
        <div class="droits-actions">
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button type="button" class="secondaire" disabled={envoi} onclick={() => { coches = [...f.avant]; refus = ""; }}><X size={16} /> Annuler</button>
            <button class="principal" disabled={envoi}><Check size={18} /> {envoi ? "…" : "Enregistrer"}</button>
          </div>
        </div>
      {/if}
    </form>
  {:else}
    {@render cartes(v.roles, "Rôles")}

    <h2 class="droits-titre">Fonctions de l'école</h2>
    {#if v.fonctions.length}{@render cartes(v.fonctions, "Fonctions de l'école")}{/if}
    {#if panneau === "creer"}
      <Fenetre fermer={fermer}>
        <form class="formulaire cloture-confirmer annee-panneau prog-feuille" onsubmit={(ev) => { ev.preventDefault(); agir("creer", { nom, modele }); }}>
          <header class="entete">
            <span class="pastille-icone"><BadgeCheck size={24} /></span>
            <div><h1>Créer une fonction</h1><p>Vous réglerez ses droits juste après.</p></div>
          </header>
          <div class="corps">
            {@render champNom()}
            <span class="etiquette" id="fonction-modele">Partir des droits de <span class="doux">(facultatif)</span></span>
            <span class="annee-jours" role="group" aria-labelledby="fonction-modele">
              {#each v.modeles as m (m.role)}
                <button type="button" class={["secondaire", modele === m.role && "choisie"]} aria-pressed={modele === m.role} onclick={() => (modele = modele === m.role ? null : m.role)}>{m.libelle}</button>
              {/each}
            </span>
            {@render boutons("Créer", !nom.trim())}
          </div>
        </form>
      </Fenetre>
    {/if}

    {#if v.changements?.length}
      <h2 class="droits-titre">Derniers changements</h2>
      <ul class="feuille droits-histoire" aria-label="Derniers changements">
        {#each v.changements as c, i (i)}
          <li>
            {#each c.quoi as q (q)}<span>{q}</span>{/each}
            <span class="doux"><UserRound size={14} /> {c.qui}, {c.quand}</span>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
{:else}
  <p class="doux">Un instant…</p>
{/if}
