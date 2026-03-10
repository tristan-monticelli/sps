# Compression Image — Concepts Fondamentaux

Les 3 piliers de la compression d'image utilises dans SPS.

---

## 1. Ondelettes (DWT — Discrete Wavelet Transform)

Une image c'est des **frequences**. Zones lisses (ciel, peau) = basses frequences. Details (texte, contours) = hautes frequences.

La DWT **separe** ces frequences :

```
Image originale          Apres 1 niveau de DWT
+--------------+         +-------+-------+
|              |         |  LL   |  HL   |
|   Photo      |   ->    | flou  | bords |
|              |         |(base) | vert. |
|              |         +-------+-------+
|              |         |  LH   |  HH   |
|              |         | bords | diag. |
+--------------+         | horiz.|       |
                         +-------+-------+
```

- **LL** (Low-Low) : version floue. Contient ~95% de l'information visuelle
- **HL** (High-Low) : bords verticaux
- **LH** (Low-High) : bords horizontaux
- **HH** (High-High) : details diagonaux. Surtout des valeurs proches de 0

On peut re-appliquer la DWT sur le LL pour avoir un LL encore plus petit (multi-niveaux). C'est comme un zoom arriere progressif.

### Comment ca marche (lifting scheme CDF 9/7)

```
Signal: [10, 12, 11, 13, 12, 14]

1. Separer pairs/impairs :
   Low  = [10, 11, 12]   (echantillons pairs)
   High = [12, 13, 14]   (echantillons impairs)

2. Predire : High -= alpha x (voisins Low)
   -> Les details deviennent des "erreurs de prediction"
   -> Si le signal est lisse, les erreurs sont ~0

3. Mettre a jour : Low += beta x (voisins High)
   -> Le Low devient une meilleure approximation

4. Repeter avec gamma, delta (4 lifting steps au total)

5. Scaler : Low /= K, High *= K
```

Les 4 coefficients de lifting CDF 9/7 :
```
alpha = -1.586134342   (predict 1)
beta  = -0.052980118   (update 1)
gamma =  0.882911075   (predict 2)
delta =  0.443506852   (update 2)
K     =  1.230174105   (scale)
```

**Pourquoi c'est utile** : apres la DWT, la plupart des coefficients (HL, LH, HH) sont proches de 0. On peut les supprimer ou les arrondir sans que l'oeil voie la difference. C'est ca le lossy.

**Inverse** : memes operations a l'envers = reconstruction parfaite (si rien n'a ete modifie = lossless).

### Multi-niveaux

```
Niveau 1 :  [LL1][HL1]    LL1 = 1/4 de l'image
            [LH1][HH1]

Niveau 2 :  [LL2][HL2][  HL1  ]    LL2 = 1/16 de l'image
            [LH2][HH2][       ]
            [   LH1   ][  HH1 ]

Niveau 3 :  [LL3]...                LL3 = 1/64 de l'image
```

Chaque niveau divise la resolution par 2. C'est ce qui permet le progressif : on envoie LL3 d'abord (tiny, flou), puis les details niveau par niveau.

---

## 2. Quantification

L'etape qui **detruit** de l'information volontairement. Controle le trade-off qualite/taille.

### Principe

```
Coefficient DWT brut :     47.3
Step de quantification :   10.0
Quantifie : round(47.3 / 10) = 5      (entier, compact)
Dequantifie : 5 x 10 = 50.0           <- on a perdu 2.7
```

### Impact du step

```
quality=100 -> step = 0.1  -> presque rien perdu, fichier gros
quality=85  -> step = 1.6  -> bon compromis
quality=50  -> step = 5.1  -> visible sur les details fins
quality=1   -> step = 10.0 -> image tres degradee, fichier tiny
```

Formule SPS : `step = (101 - quality) / 10.0`

### Pourquoi ca compresse

Les coefficients de detail (HL, LH, HH) sont deja proches de 0. Diviser par le step et arrondir -> beaucoup deviennent exactement 0. Zero = rien a stocker.

```
Avant quantification : [47.3, -2.1, 0.8, -0.3, 15.7, 0.1, -0.5]
Apres (step=5) :       [  9,    0,   0,    0,    3,   0,    0 ]
                              ^    ^    ^         ^    ^
                        Tout ca c'est gratuit, ca coute rien
```

### Quantification perceptuelle

L'oeil humain est plus sensible aux basses frequences qu'aux hautes. Donc :
- DC (LL, basses freq) : quantification fine (step x 0.25)
- Details (HH, hautes freq) : quantification agressive (step x 1.0)

On pourrait aller plus loin avec des matrices de quantification basees sur la CSF (Contrast Sensitivity Function) de l'oeil humain.

---

## 3. Entropie (rANS — range Asymmetric Numeral Systems)

Apres quantification, on a beaucoup de 0, quelques petits nombres, rarement des grands. L'encodage d'entropie exploite cette **distribution inegale**.

### Principe de Shannon

Un symbole frequent devrait prendre **peu de bits**, un symbole rare **beaucoup de bits**.

```
Donnees : [0, 0, 0, 3, 0, 0, -1, 0, 0, 0]

Distribution :
  0  apparait 8 fois (80%)  ->  ~0.3 bits par occurrence
  3  apparait 1 fois (10%)  ->  ~3.3 bits
  -1 apparait 1 fois (10%)  ->  ~3.3 bits

Sans entropie : 10 x 32 bits = 320 bits
Avec entropie : 8x0.3 + 2x3.3 ~ 9 bits      (x35 de compression!)
```

### Comment rANS fonctionne

Un seul nombre (`state`) encode tout le message. Chaque symbole modifie ce nombre proportionnellement a sa probabilite :

```
state = 8388608  (= 2^23, valeur initiale)

Encoder "0" (frequent, prob = 80%) :
  -> state change peu (on "consomme" ~0.3 bits)

Encoder "3" (rare, prob = 10%) :
  -> state change beaucoup (on "consomme" ~3.3 bits)

Quand state devient trop grand -> on ejecte des octets vers le flux de sortie
```

Le decodeur fait l'inverse : il regarde dans quelle "tranche" de probabilite tombe le state, retrouve le symbole, et restaure le state precedent.

### Formules cles (12 bits de precision)

```
PROB_SCALE = 4096  (2^12)

Chaque symbole a une frequence normalisee (somme = 4096)
  ex: symbole "0" -> freq = 3277  (80% de 4096)
      symbole "3" -> freq = 410   (10% de 4096)

Encodage :
  state = (state / freq) << 12 + (state % freq) + cdf

Decodage :
  slot = state & 4095
  -> trouver quel symbole contient ce slot dans la CDF
  state = freq * (state >> 12) + slot - cdf
```

### rANS vs Huffman vs Arithmetic

| Methode | Bits par symbole | Vitesse decode | Complexite |
|---|---|---|---|
| Huffman | Entier seulement (1, 2, 3...) | Tres rapide | Simple |
| Arithmetic | Fractionnaire (optimal) | Lent | Complexe (brevets historiques) |
| **rANS** | **Fractionnaire (quasi-optimal)** | **Rapide** | **Moyenne** |

rANS est le meilleur compromis : quasi-optimal comme l'arithmetique, rapide comme Huffman.

### Zigzag encoding

rANS travaille sur des unsigned. On convertit les signes :
```
 0 -> 0
-1 -> 1
 1 -> 2
-2 -> 3
 2 -> 4
```
Les coefficients centres autour de 0 donnent des petits unsigned -> meilleure compression.

### DPCM (Differential Pulse-Code Modulation)

Pour les coefficients DC (basses frequences), les valeurs voisines se ressemblent. Au lieu de stocker les valeurs brutes, on stocke les **differences** :

```
Brut :        [120, 122, 121, 123, 125, 124]
Differences : [120,   2,  -1,   2,   2,  -1]
                     ^^   ^^   ^^   ^^   ^^
              Beaucoup plus petits -> rANS compresse mieux
```

C'est un classique du traitement du signal.

---

## Pipeline complet

```
Image RGB
    |
    v
Conversion couleur (RGB -> YCbCr)    <- separe luminosite et couleur
    |                                    (l'oeil est plus sensible a Y)
    v
Sous-echantillonnage chroma 4:2:0    <- Cb/Cr a demi-resolution
    |                                    (l'oeil voit mal les couleurs)
    v
DWT (ondelettes, N niveaux)          <- separe frequences
    |
    v
Quantification (/ step, arrondi)     <- supprime details invisibles
    |                                    (DC: step*0.25, detail: step)
    v
DPCM sur DC                          <- reduit les valeurs DC
    |
    v
Entropie rANS                        <- compresse les zeros
    |
    v
Fichier compresse (petit)
```

Et pour decoder, tout a l'envers : rANS -> DPCM inverse -> dequantif -> DWT inverse -> YCbCr->RGB -> image.

---

## Applications au-dela du web

Ces 3 techniques sont universelles. Le codec SPS pourrait servir pour :
- **Moteur de rendu proprietaire** (jeux, apps desktop)
- **Streaming de textures** (chargement progressif de textures GPU)
- **Imagerie medicale** (compression progressive haute fidelite)
- **Cartographie** (tuiles a resolution variable)
- **Compression video** (DWT temporelle + spatiale)
- **Stockage optimise** (archivage photo avec acces par resolution)

Le Web Component n'est qu'un client parmi d'autres.
