<script lang="ts">
  // « L'école » (B34, D-093) : son nom, où elle est, ses cycles et ses salles. Le moteur dit ce
  // qui se retire et pourquoi ; l'écran montre et renvoie les choix.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { CycleEcole, EcranEcole, Renvoi, SalleEcole, TypeSalle } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import School from "@lucide/svelte/icons/school";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import Monitor from "@lucide/svelte/icons/monitor";
  import FlaskConical from "@lucide/svelte/icons/flask-conical";
  import Trophy from "@lucide/svelte/icons/trophy";
  import LibraryBig from "@lucide/svelte/icons/library-big";
  import Warehouse from "@lucide/svelte/icons/warehouse";
  import Users from "@lucide/svelte/icons/users";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Plus from "@lucide/svelte/icons/plus";
  import Minus from "@lucide/svelte/icons/minus";
  import Info from "@lucide/svelte/icons/info";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
    nomChange,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string) => void;
    visibles: string[];
    sessionFinie: () => void;
    /** Le nom de l'école s'affiche aussi dans le menu. */
    nomChange: () => void;
  } = $props();

  const icones = {
    ordinaire: DoorOpen,
    informatique: Monitor,
    laboratoire: FlaskConical,
    sport: Trophy,
    bibliotheque: LibraryBig,
    autre: Warehouse,
  };

  let v = $state<EcranEcole | null>(null);
  let panneau = $state<"" | "corriger" | "situer" | "cycle" | "ajouter" | "modifier" | "retirer">("");
  let envoi = $state(false);
  let refus = $state("");
  let lecture = 0;

  let nom = $state("");
  let statut = $state("");
  let enseignement = $state("");
  let region = $state("");
  let commune = $state("");
  let localite = $state("");
  let cycle = $state<CycleEcole | null>(null);
  let salle = $state<SalleEcole | null>(null);
  let noms = $state<string[]>([]);
  let type = $state<TypeSalle>("ordinaire");
  let places = $state<number | null>(null);
  let partageable = $state(false);

  const communes = $derived(v?.regions.find((r) => r.libelle === region)?.communes ?? []);
  const quartiers = $derived(communes.find((c) => c.libelle === commune)?.quartiers ?? []);
  const choixType = $derived(v?.types_salle.find((t) => t.type_salle === type));

  onMount(() => relire());

  // Une réponse tardive ne remplace pas ce qui vient d'être fait (E-124).
  async function relire() {
    const n = ++lecture;
    const e = await lire<EcranEcole>("/bureau/ecole");
    if (n === lecture && e) v = e;
  }
  function fermer() {
    panneau = "";
    cycle = null;
    salle = null;
    refus = "";
  }
  async function montrer(p: typeof panneau) {
    panneau = p;
    refus = "";
    await tick();
    document.querySelector(".annee-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function corriger() {
    if (!v) return;
    fermer();
    ({ nom, statut, enseignement } = v.identite);
    montrer("corriger");
  }
  function situer() {
    fermer();
    region = commune = "";
    localite = v?.localite ?? "";
    for (const r of v?.regions ?? [])
      for (const c of r.communes) if (c.quartiers.some((q) => q.code === localite)) [region, commune] = [r.libelle, c.libelle];
    montrer("situer");
  }
  // Une seule possibilité se choisit toute seule.
  function choisirRegion(r: string) {
    region = r;
    choisirCommune(communes.length === 1 ? communes[0].libelle : "");
  }
  function choisirCommune(c: string) {
    commune = c;
    localite = quartiers.length === 1 ? quartiers[0].code : "";
  }
  function choisirType(t: TypeSalle) {
    type = t;
    partageable = choixType?.partageable ?? false;
    if (panneau === "ajouter") noms = noms.map((_, i) => choixType?.noms[i] ?? "");
  }
  function ajouter() {
    fermer();
    places = null;
    noms = [""];
    panneau = "ajouter";
    choisirType("ordinaire");
    montrer("ajouter");
  }
  function combien(n: number) {
    noms = Array.from({ length: n }, (_, i) => noms[i] ?? choixType?.noms[i] ?? "");
  }
  function modifier(s: SalleEcole) {
    fermer();
    salle = s;
    noms = [s.nom];
    type = s.type_salle;
    places = s.capacite;
    partageable = s.partageable;
    montrer("modifier");
  }

  async function agir(chemin: string, corps: object) {
    lecture++;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranEcole>(`/bureau/ecole/${chemin}`, corps);
      const renomme = e.identite.nom !== v?.identite.nom;
      fermer();
      v = e;
      if (renomme) nomChange();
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
  // La version suit l'écran relu après un refus : corriger puis renvoyer suffit.
  const versionLue = () => v?.salles.flatMap((g) => g.salles).find((s) => s.salle === salle?.salle)?.version ?? salle?.version;
  const demande = (n: string) => ({ nom: n, capacite: places || null, type_salle: type, partageable });
  const enregistrerSalle = () =>
    panneau === "ajouter"
      ? agir("ajouter_salles", { demandes: noms.map(demande) })
      : agir("modifier_salle", { salle: salle?.salle, version: versionLue(), demande: demande(noms[0]) });
</script>

{#snippet renvoi(r: Renvoi)}
  {#if r.bouton && visibles.includes(r.ecran)}<button type="button" class="lien jours-lien" onclick={() => ouvrir(r.ecran)}>{r.bouton} <ArrowRight size={16} /></button>{/if}
{/snippet}

{#snippet boutons(texte: string, bloque = false, danger = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class={["principal", danger && "danger"]} disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : texte}</button>
  </div>
{/snippet}

{#snippet reglagesSalle()}
  <div class="annee-jours jours-motifs" role="group" aria-label="Quelle sorte de salle ?">
    {#each v?.types_salle ?? [] as t (t.type_salle)}
      {const Icone = $derived(icones[t.type_salle])}
      <button type="button" class={["secondaire", type === t.type_salle && "choisie"]} aria-pressed={type === t.type_salle} onclick={() => choisirType(t.type_salle)}><Icone size={17} /> {t.libelle}</button>
    {/each}
  </div>
  <div class="annee-champs">
    {#if panneau === "ajouter"}
      <span>
        <span class="etiquette" id="salle-combien">Combien ?</span>
        <span class="annee-jours ecole-combien" role="group" aria-labelledby="salle-combien">
          <button type="button" class="secondaire" aria-label="Une de moins" disabled={noms.length <= 1} onclick={() => combien(noms.length - 1)}><Minus size={18} /></button>
          <output>{noms.length}</output>
          <button type="button" class="secondaire" aria-label="Une de plus" disabled={noms.length >= (choixType?.noms.length ?? 1)} onclick={() => combien(noms.length + 1)}><Plus size={18} /></button>
        </span>
      </span>
    {:else}
      <span>
        <label class="etiquette" for="salle-nom">Nom</label>
        <span class="saisie"><PenLine size={18} /><input id="salle-nom" bind:value={noms[0]} /></span>
      </span>
    {/if}
    <span>
      <label class="etiquette" for="salle-places">{noms.length > 1 ? "Places dans chacune" : "Places"} <span class="doux">(facultatif)</span></label>
      <span class="saisie"><Users size={18} /><input id="salle-places" type="number" inputmode="numeric" min="1" max="30000" bind:value={places} /></span>
    </span>
  </div>
  {#if panneau === "ajouter"}
    <div class="ecole-noms">
      {#each noms as _, i (i)}
        <span class="saisie"><PenLine size={16} /><input aria-label={`Nom de la salle ${i + 1}`} bind:value={noms[i]} /></span>
      {/each}
    </div>
  {/if}
  <label class="jours-coche"><input type="checkbox" bind:checked={partageable} /><span>Plusieurs classes peuvent y être en même temps</span></label>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><School size={17} /><span>{v.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if v.peut_salles}<button class="principal bandeau-bouton" disabled={envoi} onclick={ajouter}><Plus size={18} /> Ajouter des salles</button>{/if}
    </div>
  </header>

  {#if v.fait}
    <Fait texte={v.fait} de={v}>
      {#if v.ensuite && visibles.includes(v.ensuite.ecran)}<span class="jours-ensuite">{v.ensuite.phrase} {@render renvoi(v.ensuite)}</span>{/if}
    </Fait>
  {/if}

  <section class="annee-corps">
    <article class="annee-bloc">
      {#if panneau === "corriger"}
        <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("corriger", { demande: { nom, statut, enseignement }, version: v?.version }); }}>
          <div>
            <label class="etiquette" for="ecole-nom">Nom de l'école</label>
            <span class="saisie"><PenLine size={18} /><input id="ecole-nom" bind:value={nom} /></span>
          </div>
          <div class="annee-champs">
            <span>
              <span class="etiquette" id="ecole-statut">École</span>
              <span class="annee-jours segments" role="group" aria-labelledby="ecole-statut">
                {#each v.statuts as s (s.valeur)}<button type="button" class={["secondaire", statut === s.valeur && "choisie"]} aria-pressed={statut === s.valeur} onclick={() => (statut = s.valeur)}>{s.libelle}</button>{/each}
              </span>
            </span>
            <span>
              <span class="etiquette" id="ecole-enseignement">Enseignement</span>
              <span class="annee-jours segments" role="group" aria-labelledby="ecole-enseignement">
                {#each v.enseignements as s (s.valeur)}<button type="button" class={["secondaire", enseignement === s.valeur && "choisie"]} aria-pressed={enseignement === s.valeur} onclick={() => (enseignement = s.valeur)}>{s.libelle}</button>{/each}
              </span>
            </span>
          </div>
          <p class="info"><Info size={18} /><span>{v.nom_a_savoir}</span></p>
          {@render boutons("Enregistrer", !nom.trim())}
        </form>
      {:else}
        <div class="jours-ligne">
          <span class="jours-icone"><School size={22} /></span>
          <div><strong class="ecole-nom">{v.identite.nom}</strong><span class="doux">{v.identite.detail}</span></div>
          {#if v.peut_situer}<button class="lien" disabled={envoi} onclick={corriger}><Pencil size={16} /> Corriger</button>{/if}
        </div>
      {/if}
      {#if panneau === "situer"}
        <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("situer", { localite: localite || null, version: v?.version }); }}>
          <div class="annee-champs">
            <span>
              <label class="etiquette" for="ecole-region">Région</label>
              <span class="saisie">
                <MapPin size={18} />
                <select id="ecole-region" value={region} onchange={(ev) => choisirRegion(ev.currentTarget.value)}>
                  <option value="">Non précisée</option>
                  {#each v.regions as r (r.libelle)}<option value={r.libelle}>{r.libelle}</option>{/each}
                </select>
              </span>
            </span>
            {#if region}
              <span>
                <label class="etiquette" for="ecole-commune">Commune</label>
                <span class="saisie">
                  <MapPin size={18} />
                  <select id="ecole-commune" value={commune} onchange={(ev) => choisirCommune(ev.currentTarget.value)}>
                    <option value="" disabled>Choisir…</option>
                    {#each communes as c (c.libelle)}<option value={c.libelle}>{c.libelle}</option>{/each}
                  </select>
                </span>
              </span>
            {/if}
            {#if commune}
              <span>
                <label class="etiquette" for="ecole-quartier">Quartier</label>
                <span class="saisie">
                  <MapPin size={18} />
                  <select id="ecole-quartier" bind:value={localite}>
                    <option value="" disabled>Choisir…</option>
                    {#each quartiers as q (q.code)}<option value={q.code}>{q.libelle}</option>{/each}
                  </select>
                </span>
              </span>
            {/if}
          </div>
          <p class="doux">Un quartier absent de la liste : choisir le plus proche.</p>
          {@render boutons("Enregistrer", !!region && !localite)}
        </form>
      {:else}
        <div class="jours-ligne">
          <span class="jours-icone"><MapPin size={22} /></span>
          <div>
            {#if v.lieu}<strong>{v.lieu}</strong>{:else}<strong>Lieu non précisé</strong><span class="doux">Région, commune et quartier de l'école.</span>{/if}
          </div>
          {#if v.peut_situer}<button class="lien" disabled={envoi} onclick={situer}><Pencil size={16} /> {v.lieu ? "Changer le lieu" : "Situer l'école"}</button>{/if}
        </div>
      {/if}
    </article>

    <article class="annee-bloc">
      <h3><GraduationCap size={20} /> Cycles</h3>
      <ul class="classes-liste">
        {#each v.cycles as c (c.cycle)}
          <li>
            <div class={["jours-ligne", !c.offert && "ecole-absent"]}>
              <span class="jours-icone">{#if c.offert}<Check size={20} />{:else}<GraduationCap size={20} />{/if}</span>
              <div>
                <strong>{c.libelle}</strong>
                <span class="doux">{c.detail}</span>
                {#if c.a_faire}<span class="annee-alerte"><Info size={16} /> {c.a_faire.phrase} {@render renvoi(c.a_faire)}</span>{/if}
              </div>
              {#if v.peut_situer}
                {#if c.offert}
                  <button class="lien danger" aria-label={`Retirer ${c.libelle}`} disabled={envoi} onclick={() => { fermer(); cycle = c; montrer("cycle"); }}><Trash2 size={16} /></button>
                {:else}
                  <button class="lien" aria-label={`Ajouter ${c.libelle}`} disabled={envoi} onclick={() => { fermer(); cycle = c; agir("ajouter_cycle", { cycle: c.cycle }); }}><Plus size={16} /> Ajouter</button>
                {/if}
              {/if}
            </div>
            {#if cycle?.cycle === c.cycle && !panneau && refus}<Refus message={refus} />{/if}
            {#if panneau === "cycle" && cycle?.cycle === c.cycle}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("retirer_cycle", { cycle: c.cycle }); }}>
                {#if c.retenu}
                  <p class="annee-alerte"><Info size={18} /> <span>Il ne se retire pas maintenant. {c.retenu}</span></p>
                  <div class="panneau-actions"><button type="button" class="secondaire" onclick={fermer}>Fermer</button></div>
                {:else}
                  <p>L'école ne le proposera plus. Il pourra être ajouté de nouveau ; les années passées ne changent pas.</p>
                  {@render boutons("Retirer", false, true)}
                {/if}
              </form>
            {/if}
          </li>
        {/each}
      </ul>
    </article>

    {#if panneau === "ajouter"}
      <Fenetre fermer={fermer}>
        <form class="formulaire cloture-confirmer annee-panneau prog-feuille" onsubmit={(ev) => { ev.preventDefault(); enregistrerSalle(); }}>
          <header class="entete">
            <span class="pastille-icone"><DoorOpen size={24} /></span>
            <div><h1>Ajouter des salles</h1><p>Une ou plusieurs du même genre, d'un coup.</p></div>
          </header>
          <div class="corps">
            {@render reglagesSalle()}
            {@render boutons(noms.length > 1 ? `Ajouter ces ${noms.length} salles` : "Ajouter", noms.some((n) => !n.trim()))}
          </div>
        </form>
      </Fenetre>
    {/if}

    {#each v.salles as g (g.type_salle)}
      {const Icone = $derived(icones[g.type_salle])}
      <article class="annee-bloc">
        <h3><Icone size={20} /> {g.titre}</h3>
        <ul class="classes-liste">
          {#each g.salles as s (s.salle)}
            <li>
              {#if panneau === "modifier" && salle?.salle === s.salle}
                <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerSalle(); }}>
                  {@render reglagesSalle()}
                  {@render boutons("Enregistrer", !noms[0].trim())}
                </form>
              {:else}
                <div class="classes-ligne">
                  <div>
                    <strong>{s.nom}</strong>
                    <span>{s.usage}</span>
                    {#if s.detail}<span class="doux">{s.detail}</span>{/if}
                    {#each s.a_savoir as t (t)}<span class="annee-alerte ecole-alerte"><Info size={16} /> {t}</span>{/each}
                  </div>
                  {#if v.peut_salles}
                    <button class="lien" aria-label={`Modifier ${s.nom}`} disabled={envoi} onclick={() => modifier(s)}><Pencil size={16} /> Modifier</button>
                    <button class="lien danger" aria-label={`Retirer ${s.nom}`} disabled={envoi} onclick={() => { fermer(); salle = s; montrer("retirer"); }}><Trash2 size={16} /></button>
                  {/if}
                </div>
                {#if panneau === "retirer" && salle?.salle === s.salle}
                  <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("retirer_salle", { salle: s.salle, version: s.version }); }}>
                    {#if s.retenue}
                      <p class="annee-alerte"><Info size={18} /> <span>{s.retenue}</span></p>
                      <div class="panneau-actions"><button type="button" class="secondaire" onclick={fermer}>Fermer</button></div>
                    {:else}
                      <p>Elle ne sera plus proposée. Les années passées la citent encore.</p>
                      {@render boutons("Retirer", false, true)}
                    {/if}
                  </form>
                {/if}
              {/if}
            </li>
          {/each}
        </ul>
      </article>
    {/each}
    {#if v.rien_salles}<div class="vide-liste"><DoorOpen size={34} /><p>{v.rien_salles}</p></div>{/if}
  </section>
{:else}
  <p class="doux">Un instant…</p>
{/if}
