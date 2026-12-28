<script lang="ts">
  // Les classes rangées par cycle et niveau (« Primaire · CM2 »), dans l'ordre du moteur.
  import School from "@lucide/svelte/icons/school";
  import type { ClasseChoix } from "../lib/types";

  let {
    id,
    classes,
    valeur = $bindable(),
    change,
    disabled = false,
    toutes = "",
  }: { id: string; classes: ClasseChoix[]; valeur: string; change: () => void; disabled?: boolean; toutes?: string } = $props();

  const groupes = $derived(
    classes.reduce<{ groupe: string; classes: ClasseChoix[] }[]>((g, c) => {
      if (g.at(-1)?.groupe === c.groupe) g.at(-1)!.classes.push(c);
      else g.push({ groupe: c.groupe, classes: [c] });
      return g;
    }, []),
  );
  const choisi = $derived(classes.find((c) => c.classe === valeur)?.groupe ?? "");
</script>

<label class="saisie outil-classe choix-classe">
  <School size={18} />
  <select {id} bind:value={valeur} onchange={change} {disabled} aria-label="Classe">
    {#if toutes}<option value="">{toutes}</option>{/if}
    {#each groupes as g (g.groupe)}
      <optgroup label={g.groupe}>
        {#each g.classes as c (c.classe)}<option value={c.classe}>{c.libelle}</option>{/each}
      </optgroup>
    {/each}
  </select>
  {#if choisi}<span class="choix-niveau">{choisi}</span>{/if}
</label>
