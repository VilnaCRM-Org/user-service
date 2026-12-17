<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Command;

use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Input\InputInterface;
use Symfony\Component\Console\Input\InputOption;
use Symfony\Component\Console\Output\OutputInterface;
use Symfony\Component\Console\Style\SymfonyStyle;

#[AsCommand(
    name: 'app:backfill-social-accounts-has-password',
    description: 'Mark social sign-up accounts that never set a password as having none.'
)]
final class BackfillSocialAccountsHasPasswordCommand extends Command
{
    private const OPTION_DRY_RUN = 'dry-run';

    public function __construct(
        private readonly BackfillSocialAccountsHasPasswordBackfiller $backfiller,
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

        (new SymfonyStyle($input, $output))->success(
            $result['dryRun']
                ? sprintf(
                    'Dry run completed: %d social accounts would be marked without a password.',
                    $result['matched']
                )
                : sprintf(
                    'Marked %d of %d social accounts as having no password.',
                    $result['modified'],
                    $result['matched']
                )
        );

        return Command::SUCCESS;
    }
}
