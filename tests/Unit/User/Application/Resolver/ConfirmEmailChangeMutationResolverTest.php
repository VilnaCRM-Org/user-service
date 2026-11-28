<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\User\Application\Command\ConfirmEmailChangeCommand;
use App\User\Application\Factory\ConfirmEmailChangeCommandFactory;
use App\User\Application\MutationInput\ConfirmEmailChangeMutationInput;
use App\User\Application\Resolver\AbstractEmailChangeTokenMutationResolver;
use App\User\Application\Resolver\ConfirmEmailChangeMutationResolver;

final class ConfirmEmailChangeMutationResolverTest extends EmailChangeTokenMutationResolverTestCase
{
    #[\Override]
    protected function createResolver(): AbstractEmailChangeTokenMutationResolver
    {
        return new ConfirmEmailChangeMutationResolver(
            $this->requests,
            $this->commandBus,
            $this->users,
            $this->validator,
            new ConfirmEmailChangeCommandFactory()
        );
    }

    #[\Override]
    protected function consumeMethod(): string
    {
        return 'consumeByConfirmationToken';
    }

    #[\Override]
    protected function commandClass(): string
    {
        return ConfirmEmailChangeCommand::class;
    }

    #[\Override]
    protected function expectedInput(string $token): object
    {
        return new ConfirmEmailChangeMutationInput($token);
    }
}
