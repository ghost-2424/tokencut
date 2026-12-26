# Guía de inicio rápido de NovaDocs

================================================================

Bienvenido a NovaDocs. Es importante destacar que esta guía te explica cómo instalar, configurar y usar la herramienta en pocos minutos.

Cabe mencionar que NovaDocs funciona en Windows, macOS y Linux, y no necesita conexión a internet para trabajar con tus archivos locales.

Básicamente, cabe destacar que la instalación es muy sencilla y rápida.

## Instalación

Please note that you need Node.js 18 or newer before you continue. Puedes comprobar tu versión con el comando `node --version`.

```bash
# install the package
npm install -g novadocs
novadocs --version
```

In order to create a new project, run the following command in your terminal:

```bash
novadocs init mi-proyecto
cd mi-proyecto
```

----------------------------------------------------------------

## Configuración

Con el fin de personalizar el comportamiento, edita el archivo `novadocs.config.json` en la raíz del proyecto.

| Opción      | Valor por defecto | Descripción                          |
|-------------|-------------------|--------------------------------------|
| puerto      | 3000              | Puerto del servidor local            |
| idioma      | es                | Idioma de la interfaz                |
| tema        | claro             | Tema visual: claro u oscuro          |

Ten en cuenta que los cambios en la configuración se aplican después de reiniciar el servidor.

Recuerda guardar tus cambios antes de cerrar el editor, porque los cambios sin guardar se pierden al salir.

## Solución de problemas

- Si el puerto 3000 está ocupado, usa `novadocs serve --puerto 3001`.
- Due to the fact that some firewalls block local ports, check your firewall settings if the page does not load.
- Consulta la documentación completa en https://novadocs.example/docs/problemas.

Recuerda guardar tus cambios antes de cerrar el editor, porque los cambios sin guardar se pierden al salir.

****************************************************************

Recuerda guardar tus cambios antes de cerrar el editor, porque los cambios sin guardar se pierden al salir.

## Preguntas frecuentes

Basically, NovaDocs stores all your documents in the `docs/` folder. En la actualidad, el formato recomendado es Markdown.

Recuerda guardar tus cambios antes de cerrar el editor, porque los cambios sin guardar se pierden al salir.

¿Necesitas más ayuda? Visita https://novadocs.example/comunidad.
