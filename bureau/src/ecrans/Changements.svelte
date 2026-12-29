<script lang="ts">
  // « Changements du jour » (B20, D-078) : les séances d'une date, celles à décider (enseignant
  // absent), et pour chacune remplacer, déplacer, annuler ou changer de salle, avec un motif.
  // Le moteur propose les remplaçants et les moments libres, refuse les conflits, rédige tout.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranChangements, GroupeChangement, LigneChangement, OptionsSeance } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Repeat from "@lucide/svelte/icons/repeat";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Search from "@lucide/svelte/icons/search";
  import School from "@lucide/svelte/icons/school";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import SearchX from "@lucide/svelte/icons/search-x";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import Clock from "@lucide/svelte/icons/clock";
  import UserRound from "@lucide/svelte/icons/user-round";
  import UserRoundCheck from "@lucide/svelte/icons/user-round-check";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import CalendarArrowUp from "@lucide/svelte/icons/calendar-arrow-up";
  import CalendarX from "@lucide/svelte/icons/calendar-x";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Wand from "@lucide/svelte/icons/wand-sparkles";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let {
    lire,
    sessionFinie,
    jour: depart,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    jour?: string;
  } = $props();

  type Choix = "remplacement" | "deplacement" | "annulation" | "changement_salle";

  let v = $state<EcranChangements | null>(null);
  let date = $state<string | null>(null);
  let groupe = $state<GroupeChangement>("a_decider");
  let classe = $state("");
  let texte = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let ouverte = $state<string | null>(null);
  let options = $state<OptionsSeance | null>(null);
  let choix = $state<Choix>("remplacement");
  let remplacant = $state("");
  let activite = $state("");
  let moment = $state(0);
  let salle = $state("");
  let motif = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ date, groupe, classe: classe || null, texte: texte.trim() || null, page });
  const pret = $derived(
    motif.trim() !== "" &&
      (choix === "annulation" ||
        (choix === "remplacement" && remplacant !== "") ||
        (choix === "deplacement" && (options?.moments.length ?? 0) > 0) ||
        (choix === "changement_salle" && salle !== "")),
  );

  onMount(() => {
    date = depart ?? null;
    relire();
  });

  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranChangements>("/bureau/changements", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranChangements) {
    v = e;
    date = e.date;
    page = e.page;
    ouverte = null;
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function filtrer(g: GroupeChangement) {
    groupe = g;
    page = 1;
    refus = "";
    relire();
  }
  function effacer() {
    texte = "";
    classe = "";
    page = 1;
    relire();
  }
  function jour(d: string | null) {
    date = d;
    page = 1;
    refus = "";
    relire();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  async function decider(l: LigneChangement) {
    if (ouverte === l.seance) {
      ouverte = null;
      return;
    }
    refus = "";
    options = null;
    ouverte = l.seance;
    choix = "remplacement";
    remplacant = "";
    activite = "";
    moment = 0;
    salle = "";
    motif = "";
    const o = await lire<OptionsSeance>("/bureau/changements/options", { seance: l.seance, date: v!.date });
    if (ouverte !== l.seance || !o) return;
    options = o;
    remplacant = o.remplacants[0]?.enseignant ?? "";
    salle = o.salles[0]?.salle ?? "";
    await tick();
    document.querySelector<HTMLElement>("#motif-changement")?.focus();
  }

  function changement() {
    const m = options!.moments[moment];
    switch (choix) {
      case "remplacement":
        return { type: "remplacement", enseignant: remplacant, activite: activite.trim() || null };
      case "deplacement":
        return { type: "deplacement", nouvelle_date: m.date, creneau_debut: m.creneau_debut, creneau_fin: m.creneau_fin };
      case "annulation":
        return { type: "annulation" };
      case "changement_salle":
        return { type: "changement_salle", salle };
    }
  }

  async function valider(l: LigneChangement) {
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranChangements>("/bureau/changements/changer", {
        vue: vue(),
        demande: { seance: l.seance, date: v!.date, changement: changement(), motif, absence: l.absence },
      });
      groupe = "changees";
      poser(e);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  async function retirer(l: LigneChangement) {
    if (!l.modification) return;
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranChangements>("/bureau/changements/retirer", { vue: vue(), modification: l.modification }));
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
      <p><CalendarClock size={17} /><span>{v.resume}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    <div class="changements-jour">
      <button class="secondaire" onclick={() => jour(v!.veille)} aria-label="Jour précédent"><ChevronLeft size={18} /></button>
      <label class="saisie changements-date">
        <CalendarDays size={18} />
        <input type="date" value={v.date} onchange={(e) => e.currentTarget.value && jour(e.currentTarget.value)} aria-label="Jour" />
      </label>
      <button class="secondaire" onclick={() => jour(v!.lendemain)} aria-label="Jour suivant"><ChevronRight size={18} /></button>
      {#if !v.aujourd_hui}<button class="lien" onclick={() => jour(null)}>Aujourd'hui</button>{/if}
    </div>

    <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
      {#each v.cartes as c, i (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if i === 0}<TriangleAlert size={17} />{:else if i === 1}<Repeat size={17} />{:else}<ListChecks size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !ouverte}<Refus message={refus} />{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input bind:value={texte} oninput={chercher} placeholder="Chercher une classe, un enseignant, une matière" autocomplete="off" aria-label="Chercher" />
        </label>
        <label class="saisie outil-classe">
          <School size={18} />
          <select bind:value={classe} onchange={() => filtrer(groupe)} aria-label="Classe">
            <option value="">Toutes les classes</option>
            {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
          </select>
        </label>
        {#if v.filtre}
          <button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>
        {/if}
      </div>

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="suivi-lignes" aria-label="Séances">
          {#each v.lignes as l (l.seance + (l.modification ?? ""))}
            <li class="suivi-ligne changement-ligne" data-matiere={l.matiere}>
              <div class="incident-tete">
                <span class="changement-heure"><Clock size={15} /> {l.heures}</span>
                <span class="ev-texte">
                  <span class={["ev-titre", l.barree && "barre"]}>{l.matiere} · {l.classe}</span>
                  <span class="doux changement-qui">
                    <UserRound size={14} /> {l.enseignant}{#if l.salle}<DoorOpen size={14} /> {l.salle}{/if}
                  </span>
                </span>
                <span class="incident-pastilles">
                  {#if l.alerte}<span class="pastille alerte"><TriangleAlert size={14} /> {l.alerte}</span>{/if}
                  {#if l.etat}<span class={["pastille", l.ton]}>{l.etat}</span>{/if}
                </span>
              </div>
              {#if l.note}<p class="doux changement-note"><PenLine size={14} /> {l.note}</p>{/if}
              {#if l.peut_changer || l.peut_retirer}
                <div class="suivi-actions changement-actions">
                  {#if l.peut_retirer}
                    <button class="lien" disabled={envoi} onclick={() => retirer(l)}><Undo2 size={16} /> Retirer le changement</button>
                  {/if}
                  {#if l.peut_changer}
                    <button class={ouverte === l.seance ? "secondaire" : "principal"} onclick={() => decider(l)}>
                      <Wand size={16} /> {ouverte === l.seance ? "Fermer" : "Décider"}
                    </button>
                  {/if}
                </div>
              {/if}
              {#if ouverte === l.seance}
                {@render panneau(l)}
              {/if}
            </li>
          {/each}
        </ul>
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
    </section>
  {/if}
{/if}

{#snippet panneau(l: LigneChangement)}
  <form
    class="panneau-suivi panneau-changement"
    onsubmit={(e) => {
      e.preventDefault();
      if (pret) valider(l);
    }}
  >
    {#if !options}
      <p class="doux">Un instant…</p>
    {:else}
      <div class="ecrire-publics" role="group" aria-label="Que faire ?">
        <button type="button" class={["ecrire-public", choix === "remplacement" && "actif"]} onclick={() => (choix = "remplacement")}><UserRoundCheck size={15} /> Faire remplacer</button>
        <button type="button" class={["ecrire-public", choix === "deplacement" && "actif"]} onclick={() => (choix = "deplacement")}><CalendarArrowUp size={15} /> Déplacer</button>
        {#if options.salles.length}
          <button type="button" class={["ecrire-public", choix === "changement_salle" && "actif"]} onclick={() => (choix = "changement_salle")}><DoorOpen size={15} /> Changer de salle</button>
        {/if}
        <button type="button" class={["ecrire-public", choix === "annulation" && "actif"]} onclick={() => (choix = "annulation")}><CalendarX size={15} /> Annuler</button>
      </div>

      {#if choix === "remplacement"}
        {#if options.remplacants.length}
          <span class="changement-etiquette">Remplaçants libres à cette heure</span>
          <ul class="changement-remplacants">
            {#each options.remplacants as r (r.enseignant)}
              <li>
                <label class={["changement-remplacant", remplacant === r.enseignant && "actif"]}>
                  <input type="radio" name="remplacant" value={r.enseignant} bind:group={remplacant} />
                  <span class="ev-texte"><span class="ev-titre">{r.nom}</span><span class="doux">{r.raison}</span></span>
                </label>
              </li>
            {/each}
          </ul>
          <label for="activite-changement">Activité <span class="doux">facultatif, s'il n'enseigne pas la matière</span></label>
          <input id="activite-changement" bind:value={activite} autocomplete="off" placeholder="Par exemple : étude surveillée" />
        {:else}
          <p class="changement-aucun"><Info size={16} /> Aucun enseignant n'est libre à cette heure : déplacer ou annuler.</p>
        {/if}
      {:else if choix === "deplacement"}
        {#if options.moments.length}
          <label for="moment-changement">Le moment, où la classe et l'enseignant sont libres</label>
          <select id="moment-changement" bind:value={moment}>
            {#each options.moments as m, i (m.date + m.creneau_debut)}<option value={i}>{m.libelle}</option>{/each}
          </select>
        {:else}
          <p class="changement-aucun"><Info size={16} /> Aucun moment libre dans les quinze prochains jours.</p>
        {/if}
      {:else if choix === "changement_salle"}
        <label for="salle-changement">Salle libre à cette heure</label>
        <select id="salle-changement" bind:value={salle}>
          {#each options.salles as s (s.salle)}<option value={s.salle}>{s.libelle}</option>{/each}
        </select>
      {/if}

      <label for="motif-changement">Motif</label>
      <input id="motif-changement" bind:value={motif} autocomplete="off" placeholder="Par exemple : enseignant absent, sortie pédagogique" />
      {#if refus}<Refus message={refus} />{/if}
      <div class="suivi-actions changement-actions">
        <button class="principal" disabled={!pret || envoi}>{envoi ? "…" : "Valider le changement"}</button>
      </div>
    {/if}
  </form>
{/snippet}
