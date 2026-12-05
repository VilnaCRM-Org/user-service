<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Command;

use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Input\InputInterface;
use Symfony\Component\Console\Input\InputOption;
use Symfony\Component\Console\Output\OutputInterface;
use Symfony\Component\Console\Style\SymfonyStyle;

/**
 * @psalm-import-type MigrationResult from EncryptPlaintextTwoFactorSecretsBackfiller
 */
#[AsCommand(
    name: 'app:encrypt-plaintext-two-factor-secrets',
    description: 'Encrypt TOTP secrets that were stored as plain text before encryption existed.'
)]
final class EncryptPlaintextTwoFactorSecretsCommand extends Command
{
    private const OPTION_DRY_RUN = 'dry-run';

    public function __construct(
        private readonly EncryptPlaintextTwoFactorSecretsBackfiller $backfiller,
    ) {
        parent::__construct();
    }

    #[\Override]
    protected function configure(): void
    {
        $this->addOption(
            self::OPTION_DRY_RUN,
            null,
            InputOption::VALUE_NONE,
            'Scan and report without updating user documents.'
        );
    }

    #[\Override]
    protected function execute(InputInterface $input, OutputInterface $output): int
    {
        $result = $this->backfiller->backfill((bool) $input->getOption(self::OPTION_DRY_RUN));
        $io = new SymfonyStyle($input, $output);

        if ($result['unrecognized'] === []) {
            $io->success($this->summary($result));

            return Command::SUCCESS;
        }

        $io->error(sprintf(
            '%d two-factor secrets are not encrypted or base32 TOTP secrets; nothing written: %s',
            count($result['unrecognized']),
            implode(', ', $result['unrecognized'])
        ));

        return Command::FAILURE;
    }

    /**
     * @param MigrationResult $result
     */
    private function summary(array $result): string
    {
        if ($result['dryRun']) {
            return sprintf(
                'Dry run completed: %d plain-text two-factor secrets would be encrypted.',
                $result['plainText']
            );
        }

        return sprintf(
            'Encrypted %d of %d plain-text two-factor secrets.',
            $result['encrypted'],
            $result['plainText']
        );
    }
}
