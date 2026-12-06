<?php

declare(strict_types=1);

namespace App\Shared\Application\EventListener;

use RuntimeException;
use Symfony\Component\Console\Event\ConsoleCommandEvent;
use Symfony\Component\HttpKernel\Event\RequestEvent;

/**
 * Refuses to serve requests or run console commands in production while a secret still
 * carries the value committed in `.env` (which `composer dump-env prod` bakes into the
 * image) or is empty.
 */
final readonly class ProductionSecretsConfigurationListener
{
    public const COMMITTED_APP_SECRET = '2e222659c5b006df8d0e68cc33913706';
    public const COMMITTED_DATABASE_PASSWORD = 'secret';

    private const DATABASE_PASSWORD_PATTERN = '#^mongodb(?:\+srv)?://[^:@/]*:([^@/]*)@#';

    public function __construct(
        private string $appEnv,
        private ?string $appSecret = null,
        private ?string $mongodbUrl = null
    ) {
    }

    public function onKernelRequest(RequestEvent $event): void
    {
        if (!$event->isMainRequest()) {
            return;
        }

        $this->assertConfigurationIsValid();
    }

    public function onConsoleCommand(ConsoleCommandEvent $event): void
    {
        if ($event->getCommand() === null) {
            return;
        }

        $this->assertConfigurationIsValid();
    }

    private function assertConfigurationIsValid(): void
    {
        if ($this->appEnv !== 'prod') {
            return;
        }

        $this->assertAppSecretIsUnique();
        $this->assertDatabasePasswordIsUnique();
    }

    private function assertAppSecretIsUnique(): void
    {
        if ($this->isUnsafe($this->appSecret ?? '', self::COMMITTED_APP_SECRET)) {
            throw new RuntimeException(
                'Set APP_SECRET in production via deployment secrets: empty or default value.'
            );
        }
    }

    private function assertDatabasePasswordIsUnique(): void
    {
        if ($this->isUnsafe($this->databasePassword(), self::COMMITTED_DATABASE_PASSWORD)) {
            throw new RuntimeException(
                'Set MONGODB_URL in production via deployment secrets: empty or default password.'
            );
        }
    }

    private function isUnsafe(string $value, string $committedDefault): bool
    {
        $trimmed = trim($value);

        return $trimmed === '' || $trimmed === $committedDefault;
    }

    private function databasePassword(): string
    {
        if (preg_match(self::DATABASE_PASSWORD_PATTERN, $this->mongodbUrl ?? '', $matches) !== 1) {
            return '';
        }

        return rawurldecode($matches[1]);
    }
}
