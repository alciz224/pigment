<script lang="ts">
  // « Voir l'emploi du temps » (B19, D-077) : une semaine datée pour une classe, un
  // enseignant, une salle ou soi, avec les changements du jour et les jours sans cours
  // (D-050). Le moteur rédige tout ; l'écran place les cases.
  import { onMount } from "svelte";
  import type { EcranEdt, VoirEdt } from "../lib/types";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarCheck from "@lucide/svelte/icons/calendar-check";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import School from "@lucide/svelte/icons/school";
  import UserRound from "@lucide/svelte/icons/user-round";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import Clock from "@lucide/svelte/icons/clock";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import Repeat from "@lucide/svelte/icons/repeat";
  import Info from "@lucide/svelte/icons/info";
  import BookOpen from "@lucide/svelte/icons/book-open";

  let {
    lire,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
  } = $props();

  let v = $state<EcranEdt | null>(null);
  let voir = $state<VoirEdt | "">("");
  let cible = $state("");
  let semaine = $state<string | null>(null);
  let charge = $state(false);
  let lecture = 0;

  onMount(relire);

  async function relire() {
    const n = ++lecture;
    charge = true;
    const corps: Record<string, unknown> = { voir: voir || null, semaine };
    if (voir === "classe") corps.classe = cible || null;
    if (voir === "enseignant") corps.enseignant = cible || null;
    if (voir === "salle") corps.salle = cible || null;
    const e = await lire<EcranEdt>("/bureau/edt", { vue: corps });
    if (n !== lecture) return;
    charge = false;
    if (!e) return;
    v = e;
    voir = e.voir;
    cible = (e.voir === "classe" ? e.classe : e.voir === "enseignant" ? e.enseignant : e.voir === "salle" ? e.salle : null) ?? "";
    semaine = e.lundi;
  }
  function regarder(x: VoirEdt) {
    voir = x;
    cible = "";
    relire();
  }
  function aller(d: string | null) {
    semaine = d;
    relire();
  }
  const liste = $derived(v ? (voir === "classe" ? v.classes : voir === "enseignant" ? v.enseignants : voir === "salle" ? v.salles : []) : []);
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><CalendarDays size={17} /><span>{v.resume}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    <div class="edt-outils">
      <div class="ecrire-publics edt-voir" role="group" aria-label="Voir">
        {#each v.choix_voir as c (c.voir)}
          <button class={["ecrire-public", voir === c.voir && "actif"]} aria-pressed={voir === c.voir} onclick={() => regarder(c.voir)}>
            {#if c.voir === "moi"}<CalendarCheck size={16} />{:else if c.voir === "classe"}<School size={16} />{:else if c.voir === "enseignant"}<UserRound size={16} />{:else}<DoorOpen size={16} />{/if}
            {c.libelle}
          </button>
        {/each}
      </div>
      {#if liste.length}
        <label class="saisie edt-cible">
          {#if voir === "classe"}<School size={18} />{:else if voir === "enseignant"}<UserRound size={18} />{:else}<DoorOpen size={18} />{/if}
          <select id="cible-edt" bind:value={cible} onchange={relire} aria-label="Qui regarder">
            {#each liste as c (c.id)}<option value={c.id}>{c.libelle}</option>{/each}
          </select>
        </label>
      {/if}
      <div class="edt-semaine">
        <button class="secondaire" onclick={() => aller(v!.precedente)} aria-label="Semaine précédente"><ChevronLeft size={18} /></button>
        <button class="secondaire" disabled={v.cette_semaine} onclick={() => aller(null)}>Cette semaine</button>
        <button class="secondaire" onclick={() => aller(v!.suivante)} aria-label="Semaine suivante"><ChevronRight size={18} /></button>
      </div>
    </div>

    {#if v.version || v.changements}
      <p class="edt-infos">
        {#if v.version}<span class="doux"><BookOpen size={15} /> {v.version}</span>{/if}
        {#if v.changements}<span class="pastille attention"><Repeat size={14} /> {v.changements}</span>{/if}
      </p>
    {/if}

    <section class={["feuille edt", charge && "charge"]}>
      <div class="edt-grille" style:--jours={v.jours.length}>
        <div class="edt-coin"><Clock size={16} /></div>
        {#each v.jours as j (j.date)}
          <div class={["edt-jour", j.aujourd_hui && "aujourdhui", j.sans_cours && "ferme"]}>
            <strong>{j.libelle}</strong>
            {#if j.aujourd_hui}<span class="pastille bon">Aujourd'hui</span>{/if}
            {#if j.sans_cours}<small>{j.sans_cours}</small>{/if}
          </div>
        {/each}
        {#each v.rangees as r (r.heures)}
          <div class="edt-heures">{r.heures}</div>
          {#each r.cases as cases, i (v.jours[i].date)}
            <div class={["edt-case", v.jours[i].aujourd_hui && "aujourdhui", v.jours[i].sans_cours && "ferme"]}>
              {#each cases as c, k (k)}
                <div class={["edt-seance", c.ton, c.barree && "barree"]}>
                  <strong class="edt-matiere">{c.matiere}</strong>
                  <span class="edt-detail">{c.detail}</span>
                  {#if c.salle}<span class="edt-salle"><MapPin size={13} /> {c.salle}</span>{/if}
                  {#if c.etat}<span class={["pastille", c.ton]}>{c.etat}</span>{/if}
                  {#if c.note}<small class="doux">{c.note}</small>{/if}
                </div>
              {/each}
            </div>
          {/each}
        {/each}
      </div>
      {#if v.vide}
        <div class="vide-liste"><CalendarDays size={34} /><p>{v.vide}</p></div>
      {/if}
    </section>
  {/if}
{/if}
