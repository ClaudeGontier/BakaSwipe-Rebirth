# BakaSwipe : pas de réflexion ni de sérialisation automatique (org.json manuel),
# OkHttp / Coil / Compose / coroutines fournissent leurs propres règles R8.
# Garder les noms de fichiers/lignes pour des stack traces lisibles.
-keepattributes SourceFile,LineNumberTable
-renamesourcefileattribute SourceFile
