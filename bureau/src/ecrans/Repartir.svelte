<script lang="ts">
  // « Répartir dans les classes » (B8, D-066) : l'inscription et la répartition sont deux étapes
  // (D96). Niveau par niveau, le moteur montre qui attend une classe, propose une répartition
  // selon les critères cochés par ordre de priorité (D-019), décrit chaque ajustement fait à la
  // main ; rien n'est écrit avant « Confirmer ».
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { Apercu, NiveauARepartir, RepartitionFaite, TableauRepartition } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Jauge from "../composants/Jauge.svelte";
  import School from "@lucide/svelte/icons/school";
  import Shuffle from "@lucide/svelte/icons/shuffle";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Users from "@lucide/svelte/icons/users";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Check from "@lucide/svelte/icons/check";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  let t = $state<TableauRepartition | null>(null);
  let choisi = $state<NiveauARepartir | null>(null);
  // Les critères cochés, dans l'ordre de priorité.
  let criteres = $state<string[]>([]);
  let maximum = $state("");
  let a = $state<Apercu | null>(null);
  let refus = $state("");
  let envoi = $state(false);
  let fait = $state<RepartitionFaite | null>(null);

  async function charger() {
    t = await lire<TableauRepartition>("/bureau/repartir/tableau");
    if (!t) return;
    criteres = t.criteres.filter((c) => c.propose).map((c) => c.code);
    const garde = choisi && t.niveaux.find((n) => n.niveau === choisi?.niveau && n.serie === choisi?.serie);
    choisir(garde || t.niveaux.find((n) => n.attente > 0) || t.niveaux[0] || null);
  }
  onMount(charger);

  function choisir(n: NiveauARepartir | null) {
    choisi = n;
    a = null;
    refus = "";
  }

  function cocher(code: string) {
    if (criteres.includes(code)) {
      criteres = criteres.filter((c) => c !== code);
      return;
    }
    const contraire = t?.criteres.find((c) => c.code === code)?.contraire;
    criteres = [...criteres.filter((c) => c !== contraire), code];
  }

  const rang = $derived(new Map(criteres.map((c, i) => [c, i + 1])));

  async function demander(affectations: [string, string | null][] | null) {
    if (!choisi) return;
    refus = "";
    try {
      a = await moteur.appeler<Apercu>("/bureau/repartir/apercu", {
        demande: {
          niveau: choisi.niveau,
          serie: choisi.serie,
          criteres,
          effectif_max: maximum ? Number(maximum) : null,
          affectations,
        },
      });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    }
  }

  // Un élève changé de classe à la main : le moteur redécrit les classes.
  function changer(inscription: string, classe: string) {
    if (!a) return;
    demander(a.lignes.map((l) => [l.inscription, l.inscription === inscription ? classe || null : l.classe]));
  }

  async function confirmer() {
    if (!a) return;
    envoi = true;
    refus = "";
    try {
      fait = await moteur.appeler<RepartitionFaite>("/bureau/repartir/confirmer", {
        affectations: a.lignes.filter((l) => l.classe).map((l) => [l.inscription, l.classe]),
      });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  async function retour() {
    fait = null;
    await charger();
  }
</script>

{#if fait}
  <section class="formulaire inscrit" aria-label="Répartition faite">
    <header class="entete">
      <span class="pastille-icone"><CircleCheck size={26} /></span>
      <div><h1>{fait.titre}</h1></div>
    </header>
    <div class="corps">
      <ul class="details-inscrit">
        {#each fait.details as d (d)}<li><Check size={18} /> {d}</li>{/each}
      </ul>
      {#if fait.refus.length || fait.avertissements.length}
        <ul class="avertissements">
          {#each [...fait.refus, ...fait.avertissements] as r (r)}<li><TriangleAlert size={17} /> {r}</li>{/each}
        </ul>
      {/if}
      <div class="actions-inscrit">
        <button class="principal" onclick={retour}><Shuffle size={18} /> Continuer la répartition</button>
      </div>
    </div>
  </section>
{:else if t}
  <header class="bandeau">
    <div>
      <h1>{t.titre}</h1>
      <p><Shuffle size={17} /> {t.resume}</p>
    </div>
  </header>
  {#if t.bloque}
    <div class="vide"><TriangleAlert size={34} /><p>{t.bloque}</p></div>
  {:else if !t.niveaux.length}
    <div class="vide"><Users size={34} /><p>Aucun élève inscrit cette année.</p></div>
  {:else}
    <div class="repartir">
      <nav class="niveaux-rep" aria-label="Niveaux">
        {#each t.niveaux as n (n.niveau + (n.serie ?? ""))}
          <button
            class={["niveau-rep", choisi === n && "actif"]}
            aria-pressed={choisi === n}
            onclick={() => choisir(n)}
          >
            <span class="ev-titre">{n.libelle}</span>
            <span class={["pastille", n.attente ? "attention" : "bon"]}>{n.detail}</span>
          </button>
        {/each}
      </nav>

      {#if choisi}
        <div class="colonne">
          <section class="classes-rep" aria-label="Classes du niveau">
            {#each a ? a.classes : choisi.classes as c (c.classe)}
              <div class="classe-rep">
                <span class="classe-rep-tete">
                  <span class="classe-rep-nom"><School size={17} /> {c.nom}</span>
                  {#if "apres" in c && c.ajout !== "+0"}<span class="classe-rep-ajout">{c.ajout}</span>{/if}
                </span>
                {#if "apres" in c}
                  <span class="classe-rep-detail">{c.apres}</span>
                  <span class="doux">{c.avant}</span>
                  {#if c.places}<Jauge jauge={c.places} />{/if}
                  {#if c.depasse}<span class="pastille attention">{c.depasse}</span>{/if}
                {:else}
                  <span class="classe-rep-detail">{c.detail}</span>
                  {#if c.places}<Jauge jauge={c.places} />{/if}
                {/if}
              </div>
            {:else}
              <p class="doux">Aucune classe à ce niveau : créer les classes d'abord.</p>
            {/each}
          </section>

          {#if choisi.sans_contact}
            <p class="alerte-ligne"><TriangleAlert size={17} /> {choisi.sans_contact}</p>
          {/if}

          {#if choisi.attente && choisi.classes.length}
            <section class="formulaire">
              <header class="entete">
                <span class="pastille-icone"><SlidersHorizontal size={24} /></span>
                <div>
                  <h1>Comment répartir</h1>
                  <p>Cocher par ordre d'importance. {t.regle}</p>
                </div>
              </header>
              <div class="corps">
                <div class="criteres" role="group" aria-label="Critères">
                  {#each t.criteres as c (c.code)}
                    <button
                      type="button"
                      class={["critere", rang.has(c.code) && "coche"]}
                      aria-pressed={rang.has(c.code)}
                      title={c.aide}
                      onclick={() => cocher(c.code)}
                    >
                      {#if rang.has(c.code)}<span class="priorite">{rang.get(c.code)}</span>{/if}
                      {c.libelle}
                    </button>
                  {/each}
                </div>
                <div class="pied-criteres">
                  <label class="champ maximum">
                    <span class="etiquette">Effectif maximum <span class="facultatif">facultatif</span></span>
                    <span class="saisie"><Users size={18} /><input id="maximum" type="number" min="1" bind:value={maximum} placeholder="Sans limite" /></span>
                  </label>
                  <button class="principal" onclick={() => demander(null)}><Shuffle size={18} /> Proposer une répartition</button>
                </div>
              </div>
            </section>
          {:else if !choisi.attente}
            <div class="vide"><CircleCheck size={34} /><p>Tous les élèves de ce niveau ont une classe.</p></div>
          {/if}

          {#if refus}<Refus message={refus} />{/if}

          {#if a}
            <section class="formulaire" aria-label="Proposition">
              <header class="entete">
                <span class="pastille-icone"><Users size={24} /></span>
                <div>
                  <h1>La proposition</h1>
                  <p>{a.resume}</p>
                </div>
              </header>
              <div class="corps">
                <div class="tableau">
                  {#each a.lignes as l (l.inscription)}
                    <div class="ligne-rep">
                      <span class="ev-texte">
                        <span class="ev-titre">{l.nom_affiche}</span>
                        <span class="doux">{l.detail}</span>
                        {#if l.raison}<span class="raison">{l.raison}</span>{/if}
                      </span>
                      <ArrowRight size={17} />
                      <span class="saisie">
                        <select
                          aria-label={`Classe de ${l.nom_affiche}`}
                          value={l.classe ?? ""}
                          onchange={(e) => changer(l.inscription, e.currentTarget.value)}
                        >
                          <option value="">Sans classe pour l'instant</option>
                          {#each a.classes as c (c.classe)}<option value={c.classe}>{c.nom}</option>{/each}
                        </select>
                      </span>
                    </div>
                  {/each}
                </div>
                {#if a.a_part.length}
                  <ul class="avertissements">
                    {#each a.a_part as p (p)}<li><TriangleAlert size={17} /> {p}</li>{/each}
                  </ul>
                {/if}
                <div class="actions-inscrit">
                  <button class="principal" disabled={!a.a_placer || envoi} onclick={confirmer}>
                    <Check size={18} /> Confirmer la répartition
                  </button>
                </div>
              </div>
            </section>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
{/if}
