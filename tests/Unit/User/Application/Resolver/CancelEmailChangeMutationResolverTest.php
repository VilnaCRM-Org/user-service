<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\User\Application\Command\CancelEmailChangeCommand;
use App\User\Application\Factory\CancelEmailChangeCommandFactory;
use App\User\Application\MutationInput\CancelEmailChangeMutationInput;
use App\User\Application\Resolver\AbstractEmailChangeTokenMutationResolver;
use App\User\Application\Resolver\CancelEmailChangeMutationResolver;

final class CancelEmailChangeMutationResolverTest extends EmailChangeTokenMutationResolverTestCase
{
    #[\Override]
    protected function createResolver(): AbstractEmailChangeTokenMutationResolver
    {
        return new CancelEmailChangeMutationResolver(
            $this->requests,
            $this->commandBus,
            $this->users,
            $this->validator,
            new CancelEmailChangeCommandFactory()
        );
    }

    #[\Override]
    protected function consumeMethod(): string
    {
        return 'consumeByCancellationToken';
    }

    #[\Override]
    protected function commandClass(): string
    {
        return CancelEmailChangeCommand::class;
    }

    #[\Override]
    protected function expectedInput(string $token): object
    {
        return new CancelEmailChangeMutationInput($token);
    }
}
