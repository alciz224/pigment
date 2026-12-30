<script lang="ts">
  // « Préparer l'année » (D-057, D-107) : les étapes dans l'ordre, cochées par le moteur d'après
  // ce qui existe. L'écran ne fait rien lui-même : chaque étape ouvre l'écran qui la fait.
  import { onMount } from "svelte";
  import type { EcranRentree, EtapeRentree, QuelleAnnee } from "../lib/types";
  import Jauge from "../composants/Jauge.svelte";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import Check from "@lucide/svelte/icons/check";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Flag from "@lucide/svelte/icons/flag";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import LayoutGrid from "@lucide/svelte/icons/layout-grid";
  import School from "@lucide/svelte/icons/school";
  import Users from "@lucide/svelte/icons/users";
  import UserRoundCheck from "@lucide/svelte/icons/user-round-check";
  import Wallet from "@lucide/svelte/icons/wallet";

  let {
    lire,
    annee = null,
    suivre,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    /** L'année choisie avant d'ouvrir une étape ; jamais affichée. */
    annee?: QuelleAnnee | null;
    suivre: (etape: EtapeRentree, annee: QuelleAnnee | null) => void;
  } = $props();

  const icones: Record<string, typeof School> = {
    ecole: School,
    annee: CalendarDays,
    classes: BookOpen,
    enseignants: UserRoundCheck,
    argent: Wallet,
    eleves: Users,
    depart: Flag,
  };

  let v = $state<EcranRentree | null>(null);
  let charge = $state(false);
  let lecture = 0;

  const chapitres = $derived(v?.chapitres.map((c) => ({ ...c, Icone: icones[c.code] ?? LayoutGrid })) ?? []);
  const etapes = $derived(chapitres.flatMap((c) => c.etapes));
  const suivante = $derived(etapes.find((e) => e.code === v?.suivante));

  onMount(() => relire(annee));

  // Une réponse tardive ne remplace pas ce qui vient d'être choisi (E-124).
  async function relire(voulue: QuelleAnnee | null) {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranRentree>("/bureau/rentree", { annee: voulue });
    if (n !== lecture) return;
    charge = false;
    if (e) v = e;
  }
  const quelle = (a: { annee: string | null }): QuelleAnnee => (a.annee ? { celle: a.annee } : "a_ouvrir");
  function aller(e: EtapeRentree) {
    const choisie = v?.annees.find((a) => a.actif);
    suivre(e, choisie ? quelle(choisie) : null);
  }
</script>

{#snippet contenu(e: EtapeRentree)}
  <span class={["rentree-etat", e.etat, e.code === v?.suivante && "suivante"]}>
    {#if e.etat === "faite"}<Check size={16} />{:else if e.etat === "attend"}<Hourglass size={14} />{/if}
  </span>
  <span class="rentree-texte">
    <strong>{e.titre}</strong>
    <span class="doux">{e.detail}</span>
  </span>
  {#if e.autre_compte}<span class="puce">Autre compte</span>{:else if e.facultative && e.etat !== "faite"}<span class="puce">Facultatif</span>{/if}
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p>{v.resume}</p>
    </div>
    {#if v.annees.length}
      <div class="annee-jours segments" role="group" aria-label="Quelle année ?">
        {#each v.annees as a (a.libelle)}
          <button type="button" class={["secondaire", a.actif && "choisie"]} aria-pressed={a.actif} disabled={charge} onclick={() => relire(quelle(a))}>{a.libelle}</button>
        {/each}
      </div>
    {/if}
  </header>

  <section class={["annee-bloc", "rentree-avance", v.pret && "pret"]}>
    <Jauge jauge={v.avancement} />
    {#if suivante}
      <div class="rentree-suite">
        {#if v.pret}<CircleCheck size={22} />{/if}
        <p>
          {#if v.phrase}<strong>{v.phrase}</strong>{:else}<span class="doux">Ensuite</span><strong>{suivante.titre}</strong>{/if}
        </p>
        {#if !v.pret}<button class="principal" onclick={() => aller(suivante)}>Continuer <ArrowRight size={18} /></button>{/if}
      </div>
    {:else if v.phrase}
      <div class="rentree-suite">
        {#if v.pret}<CircleCheck size={22} />{:else}<Hourglass size={20} />{/if}
        <p><strong>{v.phrase}</strong></p>
      </div>
    {/if}
  </section>

  <div class="rentree-chapitres">
    {#each chapitres as c (c.code)}
      <section class="annee-bloc rentree-chapitre">
        <h2><c.Icone size={19} /> {c.titre}<span class={["rentree-compte", c.fait && "fait"]}>{#if c.fait}<Check size={15} />{/if}{c.resume}</span></h2>
        <ul>
          {#each c.etapes as e (e.code)}
            <li data-etape={e.code}>
              {#if e.ouvrable}
                <button type="button" class="rentree-etape" onclick={() => aller(e)}>{@render contenu(e)}<ChevronRight size={18} /></button>
              {:else}
                <div class={["rentree-etape", "retenue"]}>{@render contenu(e)}</div>
              {/if}
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
{:else if charge}
  <p class="calme">Un instant…</p>
{/if}
