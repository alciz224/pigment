<script module lang="ts">
  // La classe et la période regardées, gardées le temps d'aller saisir une note et de revenir.
  let dernieres = { classe: "", periode: "" };
  /** Avant d'ouvrir l'écran depuis un autre : la classe et la période à montrer. */
  export function regarder(classe: string, periode: string) {
    dernieres = { classe, periode };
  }
</script>

<script lang="ts">
  // « Moyennes de la classe » (B26, D-085). Le moteur calcule, classe et rédige ; l'écran montre.
  import { onMount } from "svelte";
  import type { EcranMoyennes, GroupeMoyennes, OrdreMoyennes } from "../lib/types";
  import ChartColumn from "@lucide/svelte/icons/chart-column";
  import Users from "@lucide/svelte/icons/users";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TrendingDown from "@lucide/svelte/icons/trending-down";
  import TrendingUp from "@lucide/svelte/icons/trending-up";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import School from "@lucide/svelte/icons/school";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import NotebookPen from "@lucide/svelte/icons/notebook-pen";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import ArrowDownUp from "@lucide/svelte/icons/arrow-down-up";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Info from "@lucide/svelte/icons/info";
  import Lock from "@lucide/svelte/icons/lock";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";

  let {
    lire,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string, inscription?: string, eleve?: string, date?: string, cours?: string) => void;
    visibles: string[];
  } = $props();

  let v = $state<EcranMoyennes | null>(null);
  let classe = $state(dernieres.classe);
  let periode = $state(dernieres.periode);
  let groupe = $state<GroupeMoyennes>("tous");
  let ordre = $state<OrdreMoyennes>("rang");
  let texte = $state("");
  let charge = $state(false);
  // L'élève dont le détail est ouvert.
  let ouverte = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    const vue = { classe: classe || null, periode: periode || null, groupe, ordre, texte: texte.trim() || null };
    const e = await lire<EcranMoyennes>("/bureau/moyennes", { vue });
    if (n !== lecture) return;
    charge = false;
    if (!e) return;
    v = e;
    classe = e.classe ?? "";
    periode = e.periode ?? "";
    dernieres = { classe, periode };
  }
  function changerCadre() {
    groupe = "tous";
    texte = "";
    ouverte = "";
    relire();
  }
  function filtrer(g: GroupeMoyennes) {
    groupe = g;
    ouverte = "";
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    ouverte = "";
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    groupe = "tous";
    texte = "";
    relire();
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><ChartColumn size={17} /><span>{v.resume || v.bloque}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    <div class="outils conduite-cadre">
      <label class="saisie outil-classe">
        <School size={18} />
        <select id="classe-moyennes" bind:value={classe} onchange={changerCadre} aria-label="Classe">
          {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
        </select>
      </label>
      {#if v.periodes.length}
        <label class="saisie conduite-periode">
          <CalendarRange size={18} />
          <select id="periode-moyennes" bind:value={periode} onchange={changerCadre} aria-label="Période">
            {#each v.periodes as p (p.periode)}<option value={p.periode}>{p.libelle}</option>{/each}
          </select>
        </label>
      {/if}
    </div>

    {#if v.nature}
      <p class="info">{#if v.definitives}<Lock size={18} />{:else}<Info size={18} />{/if}<span>{v.nature}</span></p>
    {/if}

    {#if v.cartes.length}
      <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
        {#each v.cartes as c (c.groupe)}
          <li>
            <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
              <span class="carte-filtre-tete">
                {#if c.groupe === "tous"}<Users size={17} />{:else if c.groupe === "atteinte"}<CircleCheck size={17} />{:else if c.groupe === "en_dessous"}<TrendingDown size={17} />{:else}<Hourglass size={17} />{/if}
                {c.titre}
              </span>
              <span class="carte-filtre-nombre">{c.nombre}</span>
              <span class="carte-filtre-detail">{c.detail}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if v.matieres.length}
      <section class="feuille moyennes-matieres">
        <div class="moyennes-tete">
          <h2><BookOpen size={19} /> Les matières</h2>
          {#if v.reperes}
            <span class="moyennes-reperes">
              <span><TrendingUp size={16} /> La plus haute <strong>{v.reperes.plus_haute}</strong></span>
              <span><TrendingDown size={16} /> La plus basse <strong>{v.reperes.plus_basse}</strong></span>
              <span class="doux">{v.reperes.bareme}</span>
            </span>
          {/if}
        </div>
        <ul>
          {#each v.matieres as m (m.libelle)}
            <li class="moyennes-matiere">
              <span class="ev-texte">
                <strong>{m.libelle}</strong>
                <span class="doux">{m.coefficient}</span>
                {#if m.etat}<span class="absent-cours a-regler"><TriangleAlert size={15} /> {m.etat}</span>{/if}
              </span>
              {#if m.saisir && visibles.includes("notes.saisir")}
                <button class="secondaire" onclick={() => ouvrir("notes.saisir", undefined, undefined, undefined, m.saisir!)}><NotebookPen size={16} /> Saisir</button>
              {/if}
              <span class="moyennes-valeur">{m.moyenne ?? "—"}</span>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if v.periodes.length}
      <section class={["feuille moyennes-eleves", charge && "charge"]}>
        <div class="outils">
          <label class="saisie outil-recherche">
            <Search size={18} />
            <input bind:value={texte} oninput={chercher} placeholder="Chercher un élève" autocomplete="off" aria-label="Chercher un élève" />
          </label>
          <label class="saisie outil-classe">
            <ArrowDownUp size={18} />
            <select bind:value={ordre} onchange={relire} aria-label="Ordre">
              <option value="rang">Par rang</option>
              <option value="nom">Par nom</option>
            </select>
          </label>
          {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
        </div>

        {#if v.vide}
          <div class="vide-liste">
            {#if v.filtre}<SearchX size={34} />{:else}<Users size={34} />{/if}
            <p>{v.vide}</p>
            {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
          </div>
        {:else}
          <ul aria-label="Élèves">
            {#each v.lignes as l (l.inscription)}
              <li class="moyennes-eleve" data-eleve={l.nom_affiche}>
                <button class="moyennes-ligne" aria-expanded={ouverte === l.inscription} onclick={() => (ouverte = ouverte === l.inscription ? "" : l.inscription)}>
                  <span class="moyennes-rang">{l.rang ?? "—"}</span>
                  <span class="moyennes-nom">
                    <strong>{l.nom_affiche}</strong>
                    {#if l.manque}<span class="absent-cours a-regler"><Hourglass size={14} /> {l.manque}</span>{/if}
                  </span>
                  {#if l.mention}<span class={["pastille", l.ton]}>{l.mention}</span>{/if}
                  <span class="moyennes-valeur">{l.moyenne ?? "—"}</span>
                  <ChevronDown size={18} />
                </button>
                {#if ouverte === l.inscription}
                  <div class="moyennes-detail">
                    <ul>
                      {#each l.matieres as m (m.libelle)}
                        <li>
                          <span class="ev-texte">
                            <strong>{m.libelle}</strong>
                            <span class="doux">{m.coefficient}{#if m.classe}{" · "}{m.classe}{/if}</span>
                            {#if m.manque}<span class="absent-cours a-regler"><Hourglass size={14} /> {m.manque}</span>{/if}
                          </span>
                          <span class="doux">{m.rang ?? ""}</span>
                          <span class="moyennes-valeur">{m.moyenne ?? "—"}</span>
                        </li>
                      {/each}
                    </ul>
                    {#if visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver")}
                      <button class="lien" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
          <footer class="pied-liste"><span class="doux">{v.compte}</span></footer>
        {/if}
      </section>
    {/if}
  {/if}
{/if}
