<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use ApiPlatform\GraphQl\Resolver\MutationResolverInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\User\Application\Factory\CancelEmailChangeCommandFactoryInterface;
use App\User\Application\MutationInput\CancelEmailChangeMutationInput;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\Exception\EmailChangeTokenNotFoundException;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;

final readonly class CancelEmailChangeMutationResolver implements
    MutationResolverInterface
{
    public function __construct(
        private EmailChangeRequestRepositoryInterface $requestRepository,
        private CommandBusInterface $commandBus,
        private GetUserQueryHandlerInterface $getUserQueryHandler,
        private MutationInputValidator $validator,
        private CancelEmailChangeCommandFactoryInterface $commandFactory
    ) {
    }

    /**
     * @param array<string,string> $context
     */
    #[\Override]
    public function __invoke(?object $item, array $context): ?object
    {
        $args = $context['args']['input'];

        $this->validator->validate(new CancelEmailChangeMutationInput($args['token'] ?? null));

        $request = $this->requestRepository->findByCancellationToken($args['token'])
            ?? throw new EmailChangeTokenNotFoundException();
        $user = $this->getUserQueryHandler->handle($request->getUserID());

        $this->commandBus->dispatch(
            $this->commandFactory->create($user, $request)
        );

        return $user;
    }
}
