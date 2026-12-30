<script lang="ts">
  // « Années scolaires » (B31, D-090). Le moteur propose les dates, dit ce qui manque et ce que
  // fera chaque bouton ; l'écran montre, puis confirme ce qui ne se défait pas.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { CycleAnnee, DepuisRentree, EcranAnnees, PeriodeAPoser } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarPlus from "@lucide/svelte/icons/calendar-plus";
  import CalendarCheck from "@lucide/svelte/icons/calendar-check";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import ClipboardCheck from "@lucide/svelte/icons/clipboard-check";
  import School from "@lucide/svelte/icons/school";
  import Scale from "@lucide/svelte/icons/scale";
  import Play from "@lucide/svelte/icons/play";
  import Lock from "@lucide/svelte/icons/lock";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Info from "@lucide/svelte/icons/info";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
    voulue = null,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string) => void;
    visibles: string[];
    sessionFinie: () => void;
    /** L'année et la rubrique où « Préparer l'année » envoie. */
    voulue?: DepuisRentree | null;
  } = $props();

  type Panneau = "" | "ouvrir" | "passage" | "annuler" | "dates" | "appel" | "cycle" | "retirer";

  let v = $state<EcranAnnees | null>(null);
  let panneau = $state<Panneau>("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let lecture = 0;

  // Le formulaire ouvert. Un seul à la fois.
  let anneeCode = $state("");
  let debut = $state("");
  let fin = $state("");
  let repos = $state<number[]>([]);
  let abandon = $state<number | null>(0);
  let mode = $state("");
  let justification = $state<number | null>(0);
  let seuil = $state<number | null>(null);
  let bulletin = $state(true);
  let transfert = $state(true);
  let cycle = $state<CycleAnnee | null>(null);
  let decoupage = $state("");
  let base = $state("");
  let rang = $state(true);
  let periodes = $state<Record<string, PeriodeAPoser[]>>({});
  let types = $state<{ type_evaluation: string; libelle: string; poids: string }[]>([]);

  const a = $derived(v?.choisie ?? null);

  onMount(async () => {
    await relire(voulue?.annee ?? null);
    if (voulue?.rubrique === "ouvrir" && v?.ouvrir) demanderOuverture();
    if (voulue?.rubrique === "passage" && a?.passage) montrer("passage");
  });

  // Une réponse tardive ne remplace pas ce qui vient d'être fait (E-124).
  async function relire(annee: string | null = a?.annee ?? null) {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranAnnees>("/bureau/annees", { annee });
    if (n !== lecture) return;
    charge = false;
    if (e) v = e;
  }
  function fermer() {
    panneau = "";
    cycle = null;
    refus = "";
  }
  function choisir(annee: string) {
    fermer();
    relire(annee);
  }
  async function montrer(p: Panneau) {
    panneau = p;
    refus = "";
    await tick();
    document.querySelector(".annee-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function demanderOuverture() {
    fermer();
    prendre(v?.ouvrir?.choix[0]?.annee ?? "");
    montrer("ouvrir");
  }
  function prendre(code: string) {
    const c = v?.ouvrir?.choix.find((x) => x.annee === code);
    if (!c) return;
    anneeCode = c.annee;
    debut = c.date_debut;
    fin = c.date_fin;
  }
  function modifierDates() {
    if (!a) return;
    fermer();
    debut = a.regles.date_debut;
    fin = a.regles.date_fin;
    repos = [...a.regles.jours_de_repos];
    abandon = a.regles.delai_abandon_jours;
    montrer("dates");
  }
  function modifierAppel() {
    if (!a) return;
    fermer();
    mode = a.regles.mode_appel;
    justification = a.regles.delai_justification_jours;
    seuil = a.regles.seuil_alerte_absences;
    bulletin = a.regles.afficher_absences_bulletin;
    transfert = a.regles.transmettre_absences_transfert;
    montrer("appel");
  }
  function modifierCycle(c: CycleAnnee) {
    fermer();
    cycle = c;
    decoupage = c.type_periode;
    base = c.base_notation;
    rang = c.afficher_rang;
    // Chaque découpage garde ses dates : passer de l'un à l'autre ne perd rien.
    periodes = Object.fromEntries(c.decoupages.map((d) => [d.type_periode, d.periodes.map((p) => ({ ...p }))]));
    types = c.types.map((t) => ({ ...t }));
    montrer("cycle");
  }
  const basculer = (j: number) => (repos = repos.includes(j) ? repos.filter((x) => x !== j) : [...repos, j]);

  async function agir(chemin: string, corps: object) {
    // La réponse d'une lecture encore en route serait plus vieille que l'action.
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranAnnees>(chemin, corps);
      fermer();
      v = e;
      window.scrollTo({ top: 0 });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Ce qui a changé entre-temps se montre sous le refus ; la saisie reste.
        relire();
      }
    } finally {
      envoi = false;
    }
  }
  const ici = () => ({ annee: a?.annee, version: a?.version });
  const ouvrirAnnee = () => agir("/bureau/annees/ouvrir", { demande: { annee: anneeCode, date_debut: debut, date_fin: fin } });
  const enregistrerDates = () =>
    agir("/bureau/annees/dates", {
      ...ici(),
      parametres: { date_debut: debut, date_fin: fin, jours_de_repos: repos, delai_abandon_jours: abandon },
    });
  const enregistrerAppel = () =>
    agir("/bureau/annees/appel", {
      ...ici(),
      reglages: {
        mode_appel: mode,
        delai_justification_jours: justification,
        seuil_alerte_absences: seuil || null,
        afficher_absences_bulletin: bulletin,
        transmettre_absences_transfert: transfert,
      },
    });
  // La version suit l'écran relu après un refus : corriger puis renvoyer suffit.
  const versionDuCycle = () => a?.cycles.find((c) => c.cycle === cycle?.cycle)?.version ?? null;
  const enregistrerCycle = () =>
    agir("/bureau/annees/calendrier", {
      annee: a?.annee,
      reglage: {
        cycle: cycle?.cycle,
        version: versionDuCycle(),
        type_periode: decoupage,
        base_notation: base,
        afficher_rang: rang,
        periodes: periodes[decoupage].map(({ periode, date_debut, date_fin, poids }) => ({ periode, date_debut, date_fin, poids: String(poids) })),
        types: types.map(({ type_evaluation, poids }) => ({ type_evaluation, poids: String(poids) })),
      },
    });
  const datesVides = $derived(!!cycle && !!periodes[decoupage]?.some((p) => !p.date_debut || !p.date_fin));
</script>

{#snippet savoir(phrases: string[])}
  {#if phrases.length}<ul class="cloture-savoir">{#each phrases as s (s)}<li>{s}</li>{/each}</ul>{/if}
{/snippet}

{#snippet boutons(texte: string, bloque = false, danger = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class={["principal", danger && "danger"]} disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : texte}</button>
  </div>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><CalendarRange size={17} /><span>{v.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if v.ouvrir && v.annees.length}<button class="principal bandeau-bouton" disabled={envoi} onclick={demanderOuverture}><CalendarPlus size={18} /> {v.ouvrir.bouton}</button>{/if}
    </div>
  </header>

  {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
  {#if refus && !panneau}<Refus message={refus} />{/if}

  {#if v.vide && panneau !== "ouvrir"}
    <div class="vide">
      <CalendarPlus size={34} />
      <p>{v.vide}</p>
      {#if v.ouvrir}<button class="principal annee-ouvrir" onclick={demanderOuverture}><CalendarPlus size={18} /> {v.ouvrir.bouton}…</button>{/if}
    </div>
  {/if}

  {#if panneau === "ouvrir" && v.ouvrir}
    <Fenetre fermer={fermer}>
      <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); ouvrirAnnee(); }}>
        <header class="entete">
          <span class="pastille-icone"><CalendarPlus size={24} /></span>
          <div>
            <h1>Ouvrir l'année {anneeCode}</h1>
            <p>Elle se prépare tranquillement, puis on la démarre.</p>
          </div>
        </header>
        <div class="corps">
          <div class="annee-champs">
            {#if v.ouvrir.choix.length > 1}
              <span>
                <label class="etiquette" for="annee-code">Année</label>
                <span class="saisie">
                  <CalendarRange size={18} />
                  <select id="annee-code" value={anneeCode} onchange={(ev) => prendre(ev.currentTarget.value)}>
                    {#each v.ouvrir.choix as c (c.annee)}<option value={c.annee}>{c.annee}</option>{/each}
                  </select>
                </span>
              </span>
            {/if}
            <span>
              <label class="etiquette" for="annee-debut">Rentrée</label>
              <span class="saisie"><CalendarDays size={18} /><input id="annee-debut" type="date" bind:value={debut} /></span>
            </span>
            <span>
              <label class="etiquette" for="annee-fin">Dernier jour</label>
              <span class="saisie"><CalendarDays size={18} /><input id="annee-fin" type="date" bind:value={fin} /></span>
            </span>
          </div>
          {@render savoir(v.ouvrir.a_savoir)}
          {@render boutons(`Ouvrir ${anneeCode}`, !debut || !fin)}
        </div>
      </form>
    </Fenetre>
  {/if}

  {#if v.annees.length}
    <ul class="cartes-filtre annees-cartes" aria-label="Années">
      {#each v.annees as x (x.annee)}
        <li>
          <button class={["carte-filtre", x.ton, x.actif && "actif"]} aria-pressed={x.actif} disabled={envoi} onclick={() => choisir(x.annee)}>
            <span class="carte-filtre-tete">
              {#if x.ton === "bon"}<CalendarCheck size={17} />{:else if x.ton === "attention"}<Hourglass size={17} />{:else}<Lock size={17} />{/if}
              {x.etat}
            </span>
            <span class="carte-filtre-nombre">{x.libelle}</span>
            <span class="carte-filtre-detail">{x.dates}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  {#if a}
    <section class={["annee-corps", charge && "charge"]} inert={charge && !panneau}>
      <div class="annee-tete">
        <div>
          <h2>{a.libelle} <span class={["pastille", a.ton]}>{a.etat}</span></h2>
          <p class="doux">{a.phrase}</p>
        </div>
        {#if a.passage}
          <button class="principal cloture-bouton" disabled={envoi} onclick={() => { fermer(); montrer("passage"); }}>
            {#if a.passage.action === "demarrer"}<Play size={18} />{:else}<Lock size={18} />{/if} {a.passage.titre}…
          </button>
        {/if}
      </div>

      {#if panneau === "passage" && a.passage}
        <Fenetre fermer={fermer}>
          <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir(`/bureau/annees/${a.passage?.action}`, ici()); }}>
            <header class="entete">
              <span class="pastille-icone">{#if a.passage.action === "demarrer"}<Play size={24} />{:else}<Lock size={24} />{/if}</span>
              <div>
                <h1>{a.passage.titre} ?</h1>
                <p>{a.passage.obstacles.length ? "Pas encore : voici ce qui reste à faire." : "Tout est prêt. Voici ce que cela change."}</p>
              </div>
            </header>
            <div class="corps">
              {#if a.passage.obstacles.length}
                <ul class="annee-obstacles">
                  {#each a.passage.obstacles as o (o.phrase)}
                    <li>
                      <TriangleAlert size={18} /><span>{o.phrase}</span>
                      {#if o.bouton && visibles.includes(o.ecran)}<button type="button" class="secondaire" onclick={() => ouvrir(o.ecran)}>{o.bouton} <ArrowRight size={16} /></button>{/if}
                    </li>
                  {/each}
                </ul>
                <div class="panneau-actions"><button type="button" class="secondaire" onclick={fermer}><X size={16} /> Fermer</button></div>
              {:else}
                {@render savoir(a.passage.a_savoir)}
                {@render boutons(a.passage.bouton, charge)}
              {/if}
            </div>
          </form>
        </Fenetre>
      {/if}

      <div class="annee-regles">
        <article class="annee-bloc">
          <h3><CalendarDays size={18} /> Dates et jours</h3>
          {#each a.regles.phrases_dates as p (p)}<p>{p}</p>{/each}
          {#if a.peut_regler && panneau !== "dates"}<button class="lien" disabled={envoi} onclick={modifierDates}><Pencil size={15} /> Modifier les dates et les jours</button>{/if}
        </article>
        <article class="annee-bloc">
          <h3><ClipboardCheck size={18} /> Appel et absences</h3>
          {#each a.regles.phrases_appel as p (p)}<p>{p}</p>{/each}
          {#if a.peut_regler && panneau !== "appel"}<button class="lien" disabled={envoi} onclick={modifierAppel}><Pencil size={15} /> Modifier l'appel et les absences</button>{/if}
        </article>
      </div>

      {#if panneau === "dates"}
        <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerDates(); }}>
          <header class="entete"><span class="pastille-icone"><CalendarDays size={24} /></span><div><h1>Dates et jours</h1><p>Année {a.libelle}</p></div></header>
          <div class="corps">
            <div class="annee-champs">
              <span>
                <label class="etiquette" for="regle-debut">Rentrée</label>
                <span class="saisie"><CalendarDays size={18} /><input id="regle-debut" type="date" bind:value={debut} /></span>
              </span>
              <span>
                <label class="etiquette" for="regle-fin">Dernier jour</label>
                <span class="saisie"><CalendarDays size={18} /><input id="regle-fin" type="date" bind:value={fin} /></span>
              </span>
              <span>
                <label class="etiquette" for="regle-abandon">Décider après combien de jours d'absence</label>
                <span class="saisie"><Hourglass size={18} /><input id="regle-abandon" type="number" min="0" bind:value={abandon} /></span>
              </span>
            </div>
            <span class="etiquette" id="regle-repos">Jours sans cours chaque semaine</span>
            <div class="annee-jours" role="group" aria-labelledby="regle-repos">
              {#each v.jours as j (j.jour)}
                <button type="button" class={["secondaire", repos.includes(j.jour) && "choisie"]} aria-pressed={repos.includes(j.jour)} onclick={() => basculer(j.jour)}>{j.libelle}</button>
              {/each}
            </div>
            {@render boutons("Enregistrer", !debut || !fin || abandon === null)}
          </div>
        </form>
      {:else if panneau === "appel"}
        <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerAppel(); }}>
          <header class="entete"><span class="pastille-icone"><ClipboardCheck size={24} /></span><div><h1>Appel et absences</h1><p>Année {a.libelle}</p></div></header>
          <div class="corps">
            <span class="etiquette" id="regle-mode">Quand fait-on l'appel ?</span>
            <div class="annee-modes" role="radiogroup" aria-labelledby="regle-mode">
              {#each v.modes as m (m.mode)}
                <button type="button" class={["annee-mode", mode === m.mode && "choisie"]} role="radio" aria-checked={mode === m.mode} onclick={() => (mode = m.mode)}>
                  <strong>{m.libelle}</strong><span>{m.detail}</span>
                </button>
              {/each}
            </div>
            {#if a.regles.mode_a_savoir && mode !== a.regles.mode_appel}<p class="info"><Info size={18} /><span>{a.regles.mode_a_savoir}</span></p>{/if}
            <div class="annee-champs">
              <span>
                <label class="etiquette" for="regle-justification">Jours pour justifier une absence</label>
                <span class="saisie"><Hourglass size={18} /><input id="regle-justification" type="number" min="0" bind:value={justification} /></span>
              </span>
              <span>
                <label class="etiquette" for="regle-seuil">Alerte après <span class="doux">demi-journées, facultatif</span></label>
                <span class="saisie"><TriangleAlert size={18} /><input id="regle-seuil" type="number" min="1" bind:value={seuil} placeholder="Pas d'alerte" /></span>
              </span>
            </div>
            <label class="case"><input type="checkbox" bind:checked={bulletin} /> Écrire les absences sur le bulletin</label>
            <label class="case"><input type="checkbox" bind:checked={transfert} /> Écrire les absences dans le dossier de transfert</label>
            {@render boutons("Enregistrer", justification === null)}
          </div>
        </form>
      {/if}

      <h2 class="annee-titre"><School size={20} /> Calendrier de chaque cycle</h2>
      {#if a.sans_cycle}<div class="vide"><School size={34} /><p>{a.sans_cycle}</p></div>{/if}
      {#each a.cycles as c (c.cycle)}
        {#if panneau === "cycle" && cycle?.cycle === c.cycle}
          <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerCycle(); }}>
            <header class="entete"><span class="pastille-icone"><CalendarRange size={24} /></span><div><h1>{c.libelle} · {a.libelle}</h1><p>Le découpage de l'année, les notes et leurs poids</p></div></header>
            <div class="corps">
              {@render savoir(cycle.a_savoir)}
              {#if !cycle.decoupage_fixe}
                <div class="annee-jours segments" role="radiogroup" aria-label="Découpage">
                  {#each c.decoupages as d (d.type_periode)}
                    <button type="button" role="radio" aria-checked={decoupage === d.type_periode} class={["secondaire", decoupage === d.type_periode && "choisie"]} onclick={() => (decoupage = d.type_periode)}>{d.libelle}</button>
                  {/each}
                </div>
              {/if}
              <ul class="annee-periodes">
                {#each periodes[decoupage] ?? [] as p (p.periode)}
                  <li class={p.fixe ? "fixe" : ""}>
                    <strong>{p.libelle}{#if p.fixe} <Lock size={14} />{/if}</strong>
                    <label>du <input type="date" bind:value={p.date_debut} disabled={p.fixe} aria-label={`Début du ${p.libelle}`} /></label>
                    <label>au <input type="date" bind:value={p.date_fin} disabled={p.fixe} aria-label={`Fin du ${p.libelle}`} /></label>
                    <label class="annee-poids">compte <input inputmode="decimal" bind:value={p.poids} disabled={cycle.poids_fixes} aria-label={`Poids du ${p.libelle}`} /></label>
                  </li>
                {/each}
              </ul>
              <div class="annee-champs">
                <span>
                  <label class="etiquette" for="cycle-base">Moyennes sur</label>
                  <span class="saisie"><Scale size={18} /><input id="cycle-base" inputmode="decimal" bind:value={base} disabled={cycle.base_fixe} /></span>
                </span>
              </div>
              <div>
                <span class="etiquette">Ce que compte chaque évaluation <span class="doux">vide : elle ne compte pas</span></span>
                <ul class="annee-types">
                  {#each types as t (t.type_evaluation)}
                    <li><label>{t.libelle} <input inputmode="decimal" bind:value={t.poids} /></label></li>
                  {/each}
                </ul>
              </div>
              <label class="case"><input type="checkbox" bind:checked={rang} /> Imprimer le rang sur le bulletin</label>
              {@render boutons("Enregistrer le calendrier", datesVides || !String(base).trim())}
            </div>
          </form>
        {:else}
          <article class="annee-bloc annee-cycle">
            <div class="annee-cycle-tete">
              <div><h3>{c.libelle}</h3><p class="doux">{c.resume}</p></div>
              {#if c.decoupages.length}
                <button class={c.calendrier ? "secondaire" : "principal"} disabled={envoi} onclick={() => modifierCycle(c)}>
                  {#if c.calendrier}<Pencil size={16} /> Modifier{:else}<CalendarPlus size={16} /> Poser le calendrier{/if}
                </button>
              {/if}
            </div>
            {#if c.alerte}<p class="annee-alerte"><TriangleAlert size={16} /> {c.alerte}</p>{/if}
            {#if c.periodes.length}
              <ul class="annee-lues">
                {#each c.periodes as p (p.libelle)}
                  <li><strong>{p.libelle}</strong><span>{p.dates}{p.poids ? ` · ${p.poids}` : ""}</span><span class={["pastille", p.ton]}>{p.etat}</span></li>
                {/each}
              </ul>
            {/if}
            {#if c.poids}<p class="doux annee-quand"><Scale size={15} /> {c.poids}</p>{/if}
            {#if c.peut_retirer}
              {#if panneau === "retirer" && cycle?.cycle === c.cycle}
                <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("/bureau/annees/retirer_calendrier", { annee: a?.annee, calendrier: c.calendrier, version: c.version }); }}>
                  <p>Retirer ce calendrier et ses périodes ?</p>
                  {@render boutons("Retirer", false, true)}
                </form>
              {:else}
                <button class="lien danger" disabled={envoi} onclick={() => { fermer(); cycle = c; montrer("retirer"); }}><Trash2 size={15} /> Retirer ce calendrier</button>
              {/if}
            {/if}
          </article>
        {/if}
      {/each}

      {#if a.peut_annuler}
        {#if panneau === "annuler"}
          <form class="annee-bloc annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("/bureau/annees/annuler", ici()); }}>
            <p>Annuler l'ouverture de {a.libelle} ? Ses calendriers et tout ce qui a été repris disparaissent ; elle peut se rouvrir ensuite.</p>
            {@render boutons("Annuler l'ouverture", false, true)}
          </form>
        {:else}
          <button class="lien danger annee-annuler" disabled={envoi} onclick={() => { fermer(); montrer("annuler"); }}><Undo2 size={15} /> Ouverte par erreur ? Annuler l'ouverture</button>
        {/if}
      {/if}
    </section>
  {/if}
{/if}
