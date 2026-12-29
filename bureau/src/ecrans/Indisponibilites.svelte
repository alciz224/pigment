<script lang="ts">
  // « Indisponibilités » (B23, D-082) : dire quand on ne peut pas enseigner ; la direction les
  // note pour tous et voit les cours gênés, à régler dans « Changements du jour ». Le moteur
  // cale les dates, compte les cours et rédige tout.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { DeclarerIndisponibilite, EcranIndisponibilites, GroupeIndisponibilite, MomentDuJour } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import CalendarOff from "@lucide/svelte/icons/calendar-off";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import History from "@lucide/svelte/icons/history";
  import Info from "@lucide/svelte/icons/info";
  import Clock from "@lucide/svelte/icons/clock";
  import UserRound from "@lucide/svelte/icons/user-round";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Trash from "@lucide/svelte/icons/trash-2";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (code: string, inscription?: string, choisi?: string, jour?: string) => void;
    visibles: string[];
  } = $props();

  let v = $state<EcranIndisponibilites | null>(null);
  let groupe = $state<GroupeIndisponibilite | null>(null);
  let texte = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let note = $state(false);
  let aRetirer = $state("");
  let enseignant = $state("");
  let jours = $state<number[]>([]);
  let moment = $state<MomentDuJour>("journee");
  let debut = $state("");
  let fin = $state("");
  let dates = $state(false);
  let du = $state("");
  let au = $state("");
  let commentaire = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, texte: texte.trim() || null, page });
  const pret = $derived(
    jours.length > 0 && (!v?.direction || enseignant !== "") && (moment !== "heures" || (debut !== "" && fin !== "")),
  );

  onMount(relire);

  function poser(e: EcranIndisponibilites) {
    v = e;
    page = e.page;
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? null;
    aRetirer = "";
  }
  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranIndisponibilites>("/bureau/indisponibilites", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer(g: GroupeIndisponibilite) {
    groupe = g;
    page = 1;
    refus = "";
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    texte = "";
    page = 1;
    relire();
  }
  function aller(p: number) {
    page = p;
    relire();
  }
  async function noter() {
    refus = "";
    enseignant = "";
    jours = [];
    moment = "journee";
    debut = fin = du = au = commentaire = "";
    dates = false;
    note = true;
    await tick();
    document.querySelector<HTMLElement>("#indispo-qui, .indispo-jours button")?.focus();
  }
  const basculer = (j: number) => (jours = jours.includes(j) ? jours.filter((x) => x !== j) : [...jours, j]);

  async function agir(chemin: string, corps: object): Promise<boolean> {
    envoi = true;
    refus = "";
    lecture++;
    charge = false;
    try {
      poser(await moteur.appeler<EcranIndisponibilites>(chemin, { vue: vue(), ...corps }));
      return true;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
      return false;
    } finally {
      envoi = false;
    }
  }
  async function enregistrer() {
    const demande: DeclarerIndisponibilite = {
      enseignant: enseignant || null,
      jours,
      moment,
      heure_debut: moment === "heures" ? `${debut}:00.0` : null,
      heure_fin: moment === "heures" ? `${fin}:00.0` : null,
      date_debut: (dates && du) || null,
      date_fin: (dates && au) || null,
      commentaire: commentaire.trim() || null,
    };
    // Ce qui vient d'être noté doit se voir : la recherche ne le cache pas.
    texte = "";
    page = 1;
    if (await agir("/bureau/indisponibilites/declarer", { demande })) note = false;
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><CalendarOff size={17} /><span>{v.resume}</span></p>
    </div>
    {#if !v.bloque}
      <button class="principal bandeau-bouton" onclick={noter}><Plus size={18} /> Noter une indisponibilité</button>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.cartes.length}
      <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
        {#each v.cartes as c, i (c.groupe)}
          <li>
            <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
              <span class="carte-filtre-tete">
                {#if i === 0}<TriangleAlert size={17} />{:else if i === 1}<CalendarOff size={17} />{:else}<History size={17} />{/if}
                {c.titre}
              </span>
              <span class="carte-filtre-nombre">{c.nombre}</span>
              <span class="carte-filtre-detail">{c.detail}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if v.a_savoir}<p class="indispo-savoir"><TriangleAlert size={18} /> <span>{v.a_savoir}</span></p>{/if}
    {#if refus && !note}<Refus message={refus} />{/if}

    {#if note}{@render formulaire()}{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      {#if v.direction}
        <div class="outils">
          <label class="saisie outil-recherche">
            <Search size={18} />
            <input bind:value={texte} oninput={chercher} placeholder="Chercher un enseignant" autocomplete="off" aria-label="Chercher" />
          </label>
          {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
        </div>
      {/if}

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer la recherche</button>{/if}
        </div>
      {:else}
        <ul class="indispo-blocs">
          {#each v.blocs as b, i (i)}
            <li>
              {#if v.direction}<h2><UserRound size={18} /> {b.nom}</h2>{/if}
              <ul class="indispo-lignes">
                {#each b.lignes as l (l.id)}
                  <li class={["indispo-ligne", l.genes.length > 0 && "genee"]}>
                    <div class="indispo-tete">
                      <strong>{l.jour}</strong>
                      <span class="indispo-heures"><Clock size={15} /> {l.heures}</span>
                      <span class="doux">{l.periode}</span>
                      {#if aRetirer === l.id}
                        <span class="indispo-actions">
                          <button class="lien" onclick={() => (aRetirer = "")}>Garder</button>
                          <button class="principal danger" disabled={envoi} onclick={() => agir("/bureau/indisponibilites/retirer", { id: l.id })}>Oui, retirer</button>
                        </span>
                      {:else}
                        <span class="indispo-actions">
                          <button class="lien danger" onclick={() => (aRetirer = l.id)}><Trash size={15} /> Retirer</button>
                        </span>
                      {/if}
                    </div>
                    {#if l.commentaire}<p class="doux indispo-note"><PenLine size={14} /> {l.commentaire}</p>{/if}
                    {#if l.genes.length}
                      <ul class="indispo-genes">
                        {#each l.genes as g, k (k)}<li><TriangleAlert size={15} /> <span>{g}</span></li>{/each}
                      </ul>
                      {#if l.conseil}<p class="doux indispo-note"><Info size={14} /> {l.conseil}</p>{/if}
                      {#if l.a_regler_le && visibles.includes("edt.changements")}
                        <button class="secondaire indispo-regler" onclick={() => ouvrir("edt.changements", undefined, undefined, l.a_regler_le!)}>
                          <CalendarClock size={16} /> Régler ce jour
                        </button>
                      {/if}
                    {/if}
                  </li>
                {/each}
              </ul>
            </li>
          {/each}
        </ul>
        {#if v.compte}
          <footer class="pied-liste">
            <span class="doux">{v.compte}</span>
            {#if v.pages > 1}
              <span class="pages">
                <button class="secondaire" disabled={v.page <= 1} onclick={() => aller(v!.page - 1)} aria-label="Page précédente"><ChevronLeft size={17} /></button>
                <span>Page {v.page} sur {v.pages}</span>
                <button class="secondaire" disabled={v.page >= v.pages} onclick={() => aller(v!.page + 1)} aria-label="Page suivante"><ChevronRight size={17} /></button>
              </span>
            {/if}
          </footer>
        {/if}
      {/if}
    </section>
  {/if}
{/if}

{#snippet formulaire()}
  <Fenetre fermer={() => { note = false; refus = ""; }}>
    <form
      class="formulaire incident-form indispo-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (pret) enregistrer();
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><CalendarOff size={24} /></span>
        <div>
          <h1>Noter une indisponibilité</h1>
          <p>Les heures où l'on ne peut pas enseigner ici. Pas besoin de dire pourquoi.</p>
        </div>
      </header>
      <div class="corps incident-corps">
        {#if v!.direction}
          <label class="etiquette" for="indispo-qui">Enseignant</label>
          <span class="saisie">
            <UserRound size={18} />
            <select id="indispo-qui" bind:value={enseignant}>
              <option value="" disabled>Choisir</option>
              {#each v!.enseignants as t (t.valeur)}<option value={t.valeur}>{t.libelle}</option>{/each}
            </select>
          </span>
        {/if}

        <span class="incident-etiquette"><CalendarDays size={16} /> Quels jours ?</span>
        <div class="ecrire-publics indispo-jours" role="group" aria-label="Jours">
          {#each v!.jours as j (j.valeur)}
            <button type="button" class={["ecrire-public", jours.includes(j.valeur) && "actif"]} aria-pressed={jours.includes(j.valeur)} onclick={() => basculer(j.valeur)}>{j.libelle}</button>
          {/each}
        </div>

        <span class="incident-etiquette"><Clock size={16} /> À quel moment ?</span>
        <div class="ecrire-publics segments" role="group" aria-label="Moment">
          {#each v!.moments as m (m.valeur)}
            <button type="button" class={["ecrire-public", moment === m.valeur && "actif"]} aria-pressed={moment === m.valeur} onclick={() => (moment = m.valeur)}>{m.libelle}</button>
          {/each}
        </div>
        {#if moment === "heures"}
          <div class="deux">
            <span>
              <label class="etiquette" for="indispo-debut">De</label>
              <span class="saisie"><Clock size={18} /><input id="indispo-debut" type="time" bind:value={debut} /></span>
            </span>
            <span>
              <label class="etiquette" for="indispo-fin">À</label>
              <span class="saisie"><Clock size={18} /><input id="indispo-fin" type="time" bind:value={fin} /></span>
            </span>
          </div>
        {/if}

        <span class="incident-etiquette"><CalendarClock size={16} /> Jusqu'à quand ?</span>
        <div class="ecrire-publics segments" role="group" aria-label="Période">
          <button type="button" class={["ecrire-public", !dates && "actif"]} aria-pressed={!dates} onclick={() => (dates = false)}>Toute l'année</button>
          <button type="button" class={["ecrire-public", dates && "actif"]} aria-pressed={dates} onclick={() => (dates = true)}>Entre deux dates</button>
        </div>
        {#if dates}
          <div class="deux">
            <span>
              <label class="etiquette" for="indispo-du">Du <span class="facultatif">facultatif</span></label>
              <span class="saisie"><CalendarDays size={18} /><input id="indispo-du" type="date" bind:value={du} /></span>
            </span>
            <span>
              <label class="etiquette" for="indispo-au">Au <span class="facultatif">facultatif</span></label>
              <span class="saisie"><CalendarDays size={18} /><input id="indispo-au" type="date" bind:value={au} /></span>
            </span>
          </div>
        {/if}

        <label class="etiquette" for="indispo-note">Commentaire <span class="facultatif">facultatif</span></label>
        <span class="saisie"><PenLine size={18} /><input id="indispo-note" bind:value={commentaire} autocomplete="off" /></span>

        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={() => { note = false; refus = ""; }}><X size={16} /> Annuler</button>
          <button class="principal" disabled={!pret || envoi}>{envoi ? "…" : "Enregistrer"}</button>
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}
