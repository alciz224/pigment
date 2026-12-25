<script lang="ts">
  // « Notes de conduite » (B18, D-076) : la feuille d'une classe pour une période (D118,
  // D-043). Le moteur rappelle incidents et sanctions pour aider, jamais pour calculer.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranConduite, GroupeConduite, LigneConduiteVue } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Users from "@lucide/svelte/icons/users";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Flag from "@lucide/svelte/icons/flag";
  import School from "@lucide/svelte/icons/school";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Info from "@lucide/svelte/icons/info";
  import Lock from "@lucide/svelte/icons/lock";
  import Save from "@lucide/svelte/icons/save";
  import ToggleRight from "@lucide/svelte/icons/toggle-right";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  type Saisie = { valeur: string; appreciation: string; change: boolean };

  let v = $state<EcranConduite | null>(null);
  let classe = $state("");
  let periode = $state("");
  let groupe = $state<GroupeConduite>("tous");
  let texte = $state("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let saisie = $state<Record<string, Saisie>>({});
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const changees = $derived(Object.values(saisie).filter((s) => s.change).length);
  const vue = () => ({ classe: classe || null, periode: periode || null, groupe, texte: texte.trim() || null });

  onMount(relire);

  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranConduite>("/bureau/conduite", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranConduite) {
    v = e;
    classe = e.classe ?? "";
    periode = e.periode ?? "";
    // Garder ce qui est tapé et pas encore enregistré ; le reste suit le moteur.
    const suite: Record<string, Saisie> = {};
    for (const l of e.lignes) {
      const s = saisie[l.inscription];
      suite[l.inscription] = s?.change ? s : { valeur: l.valeur, appreciation: l.appreciation, change: false };
    }
    for (const [k, s] of Object.entries(saisie)) if (s.change && !(k in suite)) suite[k] = s;
    saisie = suite;
  }
  function changerCadre() {
    // Une autre classe ou période : ce qui est tapé ne s'y applique pas.
    saisie = {};
    groupe = "tous";
    texte = "";
    relire();
  }
  function filtrer(g: GroupeConduite) {
    groupe = g;
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    groupe = "tous";
    texte = "";
    relire();
  }
  function tape(l: LigneConduiteVue, champ: "valeur" | "appreciation", valeur: string) {
    const s = saisie[l.inscription] ?? { valeur: l.valeur, appreciation: l.appreciation, change: false };
    const neuf = { ...s, [champ]: valeur };
    neuf.change = neuf.valeur.trim() !== l.valeur || neuf.appreciation.trim() !== l.appreciation;
    saisie[l.inscription] = neuf;
  }

  async function enregistrer() {
    if (!v) return;
    envoi = true;
    refus = "";
    const lignes = v.lignes
      .filter((l) => saisie[l.inscription]?.change)
      .map((l) => ({
        inscription: l.inscription,
        valeur: saisie[l.inscription].valeur.trim() || null,
        appreciation: saisie[l.inscription].appreciation.trim() || null,
        version: l.version,
      }));
    try {
      const e = await moteur.appeler<EcranConduite>("/bureau/conduite/enregistrer", {
        envoi: { classe, periode, lignes },
      });
      // Les lignes refusées restent tapées ; les autres suivent le moteur.
      const refusees = new Set(e.refus.map((r) => r.nom_affiche));
      const garde: Record<string, Saisie> = {};
      for (const l of v.lignes) if (refusees.has(l.nom_affiche) && saisie[l.inscription]?.change) garde[l.inscription] = saisie[l.inscription];
      saisie = garde;
      groupe = "tous";
      texte = "";
      poser(e);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  async function activer() {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranConduite>("/bureau/conduite/activer", {}));
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><ShieldCheck size={17} /><span>{v.resume || v.regle}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else if v.inactive}
    <section class="formulaire conduite-inactive">
      <header class="entete">
        <span class="pastille-icone"><ShieldCheck size={24} /></span>
        <div>
          <h1>Note de conduite</h1>
          <p>Facultative : chaque école choisit de l'utiliser ou non.</p>
        </div>
      </header>
      <div class="corps">
        <p>{v.inactive}</p>
        {#if refus}<Refus message={refus} />{/if}
        {#if v.peut_activer}
          <button class="principal" disabled={envoi} onclick={activer}><ToggleRight size={19} /> {envoi ? "…" : "Activer la note de conduite"}</button>
        {/if}
      </div>
    </section>
  {:else}
    {#if v.fait}<p class="bandeau-fait"><CircleCheck size={18} /> {v.fait}</p>{/if}
    {#if refus}<Refus message={refus} />{/if}
    {#if v.refus.length}
      <div class="refus conduite-refus" role="alert">
        <TriangleAlert size={18} />
        <ul>{#each v.refus as r (r.nom_affiche + r.message)}<li><strong>{r.nom_affiche}</strong> : {r.message}</li>{/each}</ul>
      </div>
    {/if}

    <div class="outils conduite-cadre">
      <label class="saisie outil-classe">
        <School size={18} />
        <select id="classe-conduite" bind:value={classe} onchange={changerCadre} aria-label="Classe">
          {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
        </select>
      </label>
      {#if v.periodes.length}
        <label class="saisie conduite-periode">
          <CalendarRange size={18} />
          <select id="periode-conduite" bind:value={periode} onchange={changerCadre} aria-label="Période">
            {#each v.periodes as p (p.periode)}<option value={p.periode}>{p.libelle}</option>{/each}
          </select>
        </label>
      {/if}
    </div>

    {#if v.cartes.length}
      <ul class="cartes-filtre conduite-cartes" aria-label="Filtres">
        {#each v.cartes as c, i (c.groupe)}
          <li>
            <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
              <span class="carte-filtre-tete">
                {#if i === 0}<Users size={17} />{:else if i === 1}<Hourglass size={17} />{:else if i === 2}<CircleCheck size={17} />{:else}<Flag size={17} />{/if}
                {c.titre}
              </span>
              <span class="carte-filtre-nombre">{c.nombre}</span>
              <span class="carte-filtre-detail">{c.detail}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if v.fermee}<p class="info"><Lock size={18} /><span>{v.fermee}</span></p>{/if}

    <section class={["feuille", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input id="chercher-conduite" bind:value={texte} oninput={chercher} placeholder="Chercher un élève" autocomplete="off" aria-label="Chercher un élève" />
        </label>
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>{/if}
      </div>
      {#if v.aide && !v.fermee}<p class="doux conduite-aide"><Info size={15} /> {v.aide}</p>{/if}

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="eleves">
          {#each v.lignes as l (l.inscription)}
            <li class={["eleve conduite-ligne", saisie[l.inscription]?.change && "changee"]} data-eleve={l.nom_affiche}>
              <span class="avatar-eleve">{l.nom_affiche.charAt(0)}</span>
              <span class="nom-eleve">
                {l.nom_affiche}
                {#if l.rappel}<small class={["pastille", l.ton_rappel]}><Flag size={13} /> {l.rappel}</small>{/if}
              </span>
              <label class="saisie conduite-appreciation">
                <span class="cache">Appréciation de {l.nom_affiche}</span>
                <input
                  autocomplete="off"
                  placeholder="Appréciation (facultatif)"
                  readonly={!!v.fermee}
                  value={saisie[l.inscription]?.appreciation ?? l.appreciation}
                  oninput={(e) => tape(l, "appreciation", e.currentTarget.value)}
                />
              </label>
              <span class="saisie-note">
                <label class="note">
                  <span class="cache">Conduite de {l.nom_affiche}</span>
                  <input
                    inputmode="decimal"
                    autocomplete="off"
                    readonly={!!v.fermee}
                    value={saisie[l.inscription]?.valeur ?? l.valeur}
                    oninput={(e) => tape(l, "valeur", e.currentTarget.value)}
                  />
                  <span class="sur">/ {v.note_sur}</span>
                </label>
              </span>
            </li>
          {/each}
        </ul>
        {#if !v.fermee}
          <div class="barre-envoi">
            <span class="doux">{changees === 0 ? "Rien de changé." : `${changees} ligne${changees > 1 ? "s" : ""} à enregistrer.`}</span>
            <button class="principal" disabled={envoi || changees === 0} onclick={enregistrer}>
              <Save size={19} /><span>{envoi ? "Un instant…" : `Enregistrer (${changees})`}</span>
            </button>
          </div>
        {/if}
      {/if}
    </section>
  {/if}
{/if}
